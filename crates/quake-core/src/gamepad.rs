// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 Ironwail-style radial curve and Q2 gamepad_map.ts axial curve.
//! Port of `src/input/gamepad.ts`.

use quake_contracts::ui::{AxisDirection, ControllerAxis};

#[path = "gp_goldens.rs"]
mod gp_goldens;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StickCurve {
    Radial {
        deadzone: f64,
        outer_threshold: f64,
        exponent: f64,
    },
    Axial {
        deadzone: f64,
        exponent: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GyroTuning {
    pub enabled: bool,
    pub yaw_sensitivity: f64,
    pub pitch_sensitivity: f64,
    pub yaw_axis_z: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GamepadTuning {
    pub move_curve: StickCurve,
    pub look_curve: StickCurve,
    pub swap_sticks: bool,
    pub yaw_degrees_per_second: f64,
    pub pitch_degrees_per_second: f64,
    pub invert_pitch: bool,
    pub forward_sensitivity: f64,
    pub side_sensitivity: f64,
    pub trigger_threshold: f64,
    pub gyro: GyroTuning,
}

pub const DEFAULT_GAMEPAD_TUNING: GamepadTuning = GamepadTuning {
    move_curve: StickCurve::Radial {
        deadzone: 0.175,
        outer_threshold: 0.02,
        exponent: 2.0,
    },
    look_curve: StickCurve::Radial {
        deadzone: 0.175,
        outer_threshold: 0.02,
        exponent: 2.0,
    },
    swap_sticks: false,
    yaw_degrees_per_second: 240.0,
    pitch_degrees_per_second: 130.0,
    invert_pitch: false,
    forward_sensitivity: 1.0,
    side_sensitivity: 1.0,
    trigger_threshold: 0.2,
    gyro: GyroTuning {
        enabled: false,
        yaw_sensitivity: 1.0,
        pitch_sensitivity: 1.0,
        yaw_axis_z: false,
    },
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GamepadTuningError {
    Deadzone,
    Sensitivity,
    Trigger,
}

pub fn validate_gamepad_tuning(tuning: &GamepadTuning) -> Result<(), GamepadTuningError> {
    for curve in [tuning.move_curve, tuning.look_curve] {
        let (deadzone, exponent, outer) = match curve {
            StickCurve::Radial {
                deadzone,
                outer_threshold,
                exponent,
            } => (deadzone, exponent, Some(outer_threshold)),
            StickCurve::Axial { deadzone, exponent } => (deadzone, exponent, None),
        };
        if !deadzone.is_finite()
            || deadzone < 0.0
            || deadzone >= 1.0
            || !exponent.is_finite()
            || exponent <= 0.0
            || matches!(outer, Some(outer) if !outer.is_finite() || outer < 0.0 || deadzone + outer >= 1.0)
        {
            return Err(GamepadTuningError::Deadzone);
        }
    }
    for value in [
        tuning.yaw_degrees_per_second,
        tuning.pitch_degrees_per_second,
        tuning.forward_sensitivity,
        tuning.side_sensitivity,
        tuning.gyro.yaw_sensitivity,
        tuning.gyro.pitch_sensitivity,
    ] {
        if !value.is_finite() {
            return Err(GamepadTuningError::Sensitivity);
        }
    }
    if !tuning.trigger_threshold.is_finite()
        || tuning.trigger_threshold < 0.0
        || tuning.trigger_threshold > 1.0
    {
        return Err(GamepadTuningError::Trigger);
    }
    Ok(())
}

pub fn apply_stick_curve(axis: (f64, f64), curve: StickCurve) -> (f64, f64) {
    match curve {
        StickCurve::Axial { deadzone, exponent } => {
            let apply = |value: f64| {
                value.signum()
                    * ((value.abs() - deadzone) / (1.0 - deadzone))
                        .clamp(0.0, 1.0)
                        .powf(exponent)
            };
            (apply(axis.0), apply(axis.1))
        }
        StickCurve::Radial {
            deadzone,
            outer_threshold,
            exponent,
        } => {
            let magnitude = (axis.0 * axis.0 + axis.1 * axis.1).sqrt();
            if magnitude <= deadzone {
                return (0.0, 0.0);
            }
            let scale = ((magnitude - deadzone) / (1.0 - deadzone - outer_threshold))
                .clamp(0.0, 1.0)
                .powf(exponent)
                / magnitude;
            (axis.0 * scale, axis.1 * scale)
        }
    }
}

const AXIS_NAMES: [ControllerAxis; 6] = [
    ControllerAxis::LeftX,
    ControllerAxis::LeftY,
    ControllerAxis::RightX,
    ControllerAxis::RightY,
    ControllerAxis::LeftTrigger,
    ControllerAxis::RightTrigger,
];

pub fn controller_axis_name(axis: i32) -> Option<ControllerAxis> {
    AXIS_NAMES.get(axis as usize).copied()
}

pub fn normalized_controller_axis(axis: ControllerAxis, raw: f64) -> f64 {
    (raw / 32767.0).clamp(
        if matches!(
            axis,
            ControllerAxis::LeftTrigger | ControllerAxis::RightTrigger
        ) {
            0.0
        } else {
            -1.0
        },
        1.0,
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GamepadSample {
    pub move_: (f64, f64),
    pub look_degrees: (f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GyroCalibrationState {
    Idle,
    Calibrating { progress: f64, samples: u32 },
    Ready { bias: [f64; 3] },
}

struct GyroCapture {
    start: f64,
    last: f64,
    samples: u32,
    mean: [f64; 3],
    deviation: [f64; 3],
}

const GYRO_CALIBRATION_DURATION: f64 = 2000.0;
const GYRO_CALIBRATION_SAMPLES: u32 = 64;

pub struct GamepadInput {
    tuning: GamepadTuning,
    axes: std::collections::HashMap<ControllerAxis, f64>,
    preview_axes: std::collections::HashMap<ControllerAxis, f64>,
    gyro_sample: Option<[f64; 3]>,
    gyro_bias: Option<[f64; 3]>,
    calibrating: bool,
    capture: Option<GyroCapture>,
}

impl GamepadInput {
    pub fn new() -> Result<Self, GamepadTuningError> {
        GamepadInput::with_tuning(DEFAULT_GAMEPAD_TUNING)
    }

    pub fn with_tuning(tuning: GamepadTuning) -> Result<Self, GamepadTuningError> {
        validate_gamepad_tuning(&tuning)?;
        Ok(Self {
            tuning,
            axes: std::collections::HashMap::new(),
            preview_axes: std::collections::HashMap::new(),
            gyro_sample: None,
            gyro_bias: None,
            calibrating: false,
            capture: None,
        })
    }

    pub fn preview_axis(&mut self, axis: ControllerAxis, value: f64) {
        self.preview_axes.insert(axis, value.clamp(-1.0, 1.0));
    }

    pub fn preview(&self) -> ((f64, f64), (f64, f64), (f64, f64), (f64, f64)) {
        let left = (
            self.preview_axes
                .get(&ControllerAxis::LeftX)
                .copied()
                .unwrap_or(0.0),
            self.preview_axes
                .get(&ControllerAxis::LeftY)
                .copied()
                .unwrap_or(0.0),
        );
        let right = (
            self.preview_axes
                .get(&ControllerAxis::RightX)
                .copied()
                .unwrap_or(0.0),
            self.preview_axes
                .get(&ControllerAxis::RightY)
                .copied()
                .unwrap_or(0.0),
        );
        let move_ = if self.tuning.swap_sticks { right } else { left };
        let look = if self.tuning.swap_sticks { left } else { right };
        (
            move_,
            apply_stick_curve(move_, self.tuning.move_curve),
            look,
            apply_stick_curve(look, self.tuning.look_curve),
        )
    }

    pub fn axis(&mut self, axis: ControllerAxis, value: f64) {
        self.preview_axis(axis, value);
        self.axes.insert(axis, value.clamp(-1.0, 1.0));
    }

    pub fn gyro_enabled(&self) -> bool {
        self.tuning.gyro.enabled
    }

    pub fn set_gyro_enabled(&mut self, enabled: bool) {
        self.tuning.gyro.enabled = enabled;
    }

    pub fn gyro_calibration(&self) -> GyroCalibrationState {
        if self.calibrating {
            let progress = match &self.capture {
                None => 0.0,
                Some(capture) => ((capture.last - capture.start) / GYRO_CALIBRATION_DURATION)
                    .min(1.0)
                    .min(capture.samples as f64 / GYRO_CALIBRATION_SAMPLES as f64),
            };
            GyroCalibrationState::Calibrating {
                progress,
                samples: self
                    .capture
                    .as_ref()
                    .map(|capture| capture.samples)
                    .unwrap_or(0),
            }
        } else {
            match self.gyro_bias {
                Some(bias) => GyroCalibrationState::Ready { bias },
                None => GyroCalibrationState::Idle,
            }
        }
    }

    pub fn begin_gyro_calibration(&mut self) {
        self.calibrating = true;
        self.capture = None;
        self.gyro_sample = None;
    }

    pub fn cancel_gyro_calibration(&mut self) {
        self.calibrating = false;
        self.capture = None;
        self.gyro_sample = None;
    }

    pub fn reset_gyro_calibration(&mut self) {
        self.cancel_gyro_calibration();
        self.gyro_bias = None;
    }

    pub fn gyro(
        &mut self,
        value: [f64; 3],
        time_milliseconds: f64,
        aiming: bool,
    ) -> Result<(), GamepadSampleError> {
        if value.iter().any(|component| !component.is_finite())
            || !time_milliseconds.is_finite()
            || time_milliseconds < 0.0
        {
            return Err(GamepadSampleError);
        }
        self.gyro_sample = if aiming { Some(value) } else { None };
        if !self.calibrating {
            return Ok(());
        }
        self.gyro_sample = None;
        let magnitude = (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt();
        if magnitude > 0.15 {
            self.capture = None;
            return Ok(());
        }
        let mut previous = self.capture.take();
        if let Some(capture) = &previous {
            if time_milliseconds == capture.last {
                self.capture = previous;
                return Ok(());
            }
            if time_milliseconds < capture.last || time_milliseconds - capture.last > 250.0 {
                previous = None;
            }
        }
        let Some(previous) = previous else {
            self.capture = Some(GyroCapture {
                start: time_milliseconds,
                last: time_milliseconds,
                samples: 1,
                mean: value,
                deviation: [0.0; 3],
            });
            return Ok(());
        };
        let samples = previous.samples + 1;
        let mean = [
            previous.mean[0] + (value[0] - previous.mean[0]) / samples as f64,
            previous.mean[1] + (value[1] - previous.mean[1]) / samples as f64,
            previous.mean[2] + (value[2] - previous.mean[2]) / samples as f64,
        ];
        let deviation = [
            previous.deviation[0] + (value[0] - previous.mean[0]) * (value[0] - mean[0]),
            previous.deviation[1] + (value[1] - previous.mean[1]) * (value[1] - mean[1]),
            previous.deviation[2] + (value[2] - previous.mean[2]) * (value[2] - mean[2]),
        ];
        if deviation.iter().cloned().fold(0.0, f64::max) / (samples - 1) as f64 > 0.01f64 * 0.01 {
            self.capture = None;
            return Ok(());
        }
        if time_milliseconds - previous.start >= GYRO_CALIBRATION_DURATION
            && samples >= GYRO_CALIBRATION_SAMPLES
        {
            self.gyro_bias = Some(mean);
            self.cancel_gyro_calibration();
            return Ok(());
        }
        self.capture = Some(GyroCapture {
            start: previous.start,
            last: time_milliseconds,
            samples,
            mean,
            deviation,
        });
        Ok(())
    }

    pub fn sample(&self, frame_milliseconds: f64) -> GamepadSample {
        let left = (
            self.axes
                .get(&ControllerAxis::LeftX)
                .copied()
                .unwrap_or(0.0),
            self.axes
                .get(&ControllerAxis::LeftY)
                .copied()
                .unwrap_or(0.0),
        );
        let right = (
            self.axes
                .get(&ControllerAxis::RightX)
                .copied()
                .unwrap_or(0.0),
            self.axes
                .get(&ControllerAxis::RightY)
                .copied()
                .unwrap_or(0.0),
        );
        let move_ = apply_stick_curve(
            if self.tuning.swap_sticks { right } else { left },
            self.tuning.move_curve,
        );
        let look = apply_stick_curve(
            if self.tuning.swap_sticks { left } else { right },
            self.tuning.look_curve,
        );
        let seconds = frame_milliseconds / 1000.0;
        let gyro = self.tuning.gyro;
        let gyro_scale = if gyro.enabled && !self.calibrating && self.gyro_sample.is_some() {
            (180.0 / std::f64::consts::PI) * seconds
        } else {
            0.0
        };
        let gyro_yaw = self
            .gyro_sample
            .map(|sample| {
                sample[if gyro.yaw_axis_z { 2 } else { 1 }]
                    - self
                        .gyro_bias
                        .map(|bias| bias[if gyro.yaw_axis_z { 2 } else { 1 }])
                        .unwrap_or(0.0)
            })
            .unwrap_or(0.0);
        let gyro_pitch = self
            .gyro_sample
            .map(|sample| sample[0] - self.gyro_bias.map(|bias| bias[0]).unwrap_or(0.0))
            .unwrap_or(0.0);
        GamepadSample {
            move_: (
                move_.0 * self.tuning.side_sensitivity,
                -move_.1 * self.tuning.forward_sensitivity,
            ),
            look_degrees: (
                look.0 * self.tuning.yaw_degrees_per_second * seconds
                    - gyro_yaw * gyro.yaw_sensitivity * gyro_scale,
                (look.1 * self.tuning.pitch_degrees_per_second * seconds
                    - gyro_pitch * gyro.pitch_sensitivity * gyro_scale)
                    * if self.tuning.invert_pitch { -1.0 } else { 1.0 },
            ),
        }
    }

    pub fn clear(&mut self) {
        self.preview_axes.clear();
        self.axes.clear();
        self.cancel_gyro_calibration();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GamepadSampleError;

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

    fn vec(value: (f64, f64)) -> String {
        format!("{},{}", num(value.0), num(value.1))
    }

    fn run_case(case: &gp_goldens::GpCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        let radial = StickCurve::Radial {
            deadzone: 0.175,
            outer_threshold: 0.02,
            exponent: 2.0,
        };
        let axial = StickCurve::Axial {
            deadzone: 0.175,
            exponent: 2.0,
        };
        match case.name {
            "curves" => {
                let inputs: &[(&str, (f64, f64), StickCurve)] = &[
                    ("radial-center", (0.0, 0.0), radial),
                    ("radial-inside", (0.1, 0.0), radial),
                    ("radial-edge", (0.175, 0.0), radial),
                    ("radial-half", (0.5, 0.0), radial),
                    ("radial-full", (1.0, 0.0), radial),
                    ("radial-diag", (0.5, 0.5), radial),
                    ("radial-neg", (-0.5, 0.0), radial),
                    ("axial-center", (0.0, 0.0), axial),
                    ("axial-half", (0.5, -0.5), axial),
                    ("axial-full", (1.0, 1.0), axial),
                    ("axial-over", (1.4, 0.0), axial),
                ];
                for (key, axis, curve) in inputs {
                    obs.push((key.to_string(), vec(apply_stick_curve(*axis, *curve))));
                }
            }
            "axis-names" => {
                for (key, axis) in [
                    ("0", 0),
                    ("1", 1),
                    ("2", 2),
                    ("3", 3),
                    ("4", 4),
                    ("5", 5),
                    ("6", 6),
                    ("neg", -1),
                ] {
                    obs.push((
                        key.to_string(),
                        controller_axis_name(axis)
                            .map(|value| value.name())
                            .unwrap_or("null")
                            .to_string(),
                    ));
                }
                obs.push((
                    "norm-x-max".to_string(),
                    num(normalized_controller_axis(ControllerAxis::LeftX, 32767.0)),
                ));
                obs.push((
                    "norm-x-over".to_string(),
                    num(normalized_controller_axis(ControllerAxis::LeftX, 65534.0)),
                ));
                obs.push((
                    "norm-trig".to_string(),
                    num(normalized_controller_axis(
                        ControllerAxis::LeftTrigger,
                        -100.0,
                    )),
                ));
                obs.push((
                    "norm-trig-half".to_string(),
                    num(normalized_controller_axis(
                        ControllerAxis::RightTrigger,
                        16383.0,
                    )),
                ));
            }
            "validate" => {
                let base = || DEFAULT_GAMEPAD_TUNING;
                let mut deadzone_neg = base();
                deadzone_neg.move_curve = StickCurve::Radial {
                    deadzone: -0.1,
                    outer_threshold: 0.02,
                    exponent: 2.0,
                };
                let mut deadzone_one = base();
                deadzone_one.move_curve = StickCurve::Radial {
                    deadzone: 1.0,
                    outer_threshold: 0.02,
                    exponent: 2.0,
                };
                let mut exponent_zero = base();
                exponent_zero.look_curve = StickCurve::Axial {
                    deadzone: 0.1,
                    exponent: 0.0,
                };
                let mut outer_sum = base();
                outer_sum.move_curve = StickCurve::Radial {
                    deadzone: 0.9,
                    outer_threshold: 0.2,
                    exponent: 2.0,
                };
                let mut sensitivity_nan = base();
                sensitivity_nan.yaw_degrees_per_second = f64::NAN;
                let mut trigger_high = base();
                trigger_high.trigger_threshold = 1.1;
                let mut trigger_neg = base();
                trigger_neg.trigger_threshold = -0.1;
                for (key, tuning) in [
                    ("default", base()),
                    ("deadzone-neg", deadzone_neg),
                    ("deadzone-one", deadzone_one),
                    ("exponent-zero", exponent_zero),
                    ("outer-sum", outer_sum),
                    ("sensitivity-nan", sensitivity_nan),
                    ("trigger-high", trigger_high),
                    ("trigger-neg", trigger_neg),
                ] {
                    obs.push((
                        key.to_string(),
                        match validate_gamepad_tuning(&tuning) {
                            Ok(()) => "ok",
                            Err(_) => "RangeError",
                        }
                        .to_string(),
                    ));
                }
            }
            "sticks" => {
                let mut gamepad = GamepadInput::new().unwrap();
                gamepad.axis(ControllerAxis::LeftX, 1.0);
                gamepad.axis(ControllerAxis::LeftY, 0.5);
                gamepad.axis(ControllerAxis::RightX, 0.25);
                gamepad.axis(ControllerAxis::RightY, -0.75);
                let (move_raw, move_curved, look_raw, look_curved) = gamepad.preview();
                let sampled = gamepad.sample(16.0);
                obs.push(("move-raw".to_string(), vec(move_raw)));
                obs.push(("move-curved".to_string(), vec(move_curved)));
                obs.push(("look-raw".to_string(), vec(look_raw)));
                obs.push(("look-curved".to_string(), vec(look_curved)));
                obs.push(("sample-move".to_string(), vec(sampled.move_)));
                obs.push(("sample-look".to_string(), vec(sampled.look_degrees)));
            }
            "swap" => {
                let mut tuning = DEFAULT_GAMEPAD_TUNING;
                tuning.swap_sticks = true;
                let mut gamepad = GamepadInput::with_tuning(tuning).unwrap();
                gamepad.axis(ControllerAxis::LeftX, 1.0);
                gamepad.axis(ControllerAxis::RightX, 0.5);
                let (move_raw, _, look_raw, _) = gamepad.preview();
                obs.push(("move-raw".to_string(), vec(move_raw)));
                obs.push(("look-raw".to_string(), vec(look_raw)));
            }
            "gyro" => {
                let mut tuning = DEFAULT_GAMEPAD_TUNING;
                tuning.gyro = GyroTuning {
                    enabled: true,
                    yaw_sensitivity: 1.0,
                    pitch_sensitivity: 1.0,
                    yaw_axis_z: false,
                };
                let mut gamepad = GamepadInput::with_tuning(tuning).unwrap();
                gamepad.gyro([0.1, 0.2, 0.0], 1000.0, true).unwrap();
                let sampled = gamepad.sample(16.0);
                obs.push((
                    "calibration".to_string(),
                    match gamepad.gyro_calibration() {
                        GyroCalibrationState::Idle => "idle",
                        _ => "other",
                    }
                    .to_string(),
                ));
                obs.push(("sample-look".to_string(), vec(sampled.look_degrees)));
            }
            "gyro-cal-progress" => {
                let mut gamepad = GamepadInput::new().unwrap();
                gamepad.begin_gyro_calibration();
                for index in 0..63 {
                    gamepad
                        .gyro([0.01, 0.02, 0.03], index as f64 * 30.0, true)
                        .unwrap();
                }
                obs.push((
                    "progress".to_string(),
                    match gamepad.gyro_calibration() {
                        GyroCalibrationState::Calibrating { samples, .. } => {
                            format!("calibrating:{samples}")
                        }
                        GyroCalibrationState::Ready { .. } => "ready".to_string(),
                        GyroCalibrationState::Idle => "idle".to_string(),
                    },
                ));
            }
            "gyro-cal-done" => {
                let mut gamepad = GamepadInput::new().unwrap();
                gamepad.begin_gyro_calibration();
                for index in 0..64 {
                    gamepad
                        .gyro([0.01, 0.02, 0.03], index as f64 * 30.0, true)
                        .unwrap();
                }
                obs.push((
                    "state".to_string(),
                    match gamepad.gyro_calibration() {
                        GyroCalibrationState::Calibrating { samples, .. } => {
                            format!("calibrating:{samples}")
                        }
                        GyroCalibrationState::Ready { bias } => {
                            format!("ready:{},{}", num(bias[0]), num(bias[1]))
                        }
                        GyroCalibrationState::Idle => "idle".to_string(),
                    },
                ));
            }
            "gyro-cal-motion" => {
                let mut gamepad = GamepadInput::new().unwrap();
                gamepad.begin_gyro_calibration();
                for index in 0..10 {
                    gamepad
                        .gyro([0.01, 0.02, 0.03], index as f64 * 30.0, true)
                        .unwrap();
                }
                gamepad.gyro([5.0, 0.0, 0.0], 300.0, true).unwrap();
                gamepad.gyro([0.01, 0.02, 0.03], 330.0, true).unwrap();
                obs.push((
                    "state".to_string(),
                    match gamepad.gyro_calibration() {
                        GyroCalibrationState::Calibrating { samples, .. } => {
                            format!("calibrating:{samples}")
                        }
                        GyroCalibrationState::Ready { bias } => {
                            format!("ready:{},{}", num(bias[0]), num(bias[1]))
                        }
                        GyroCalibrationState::Idle => "idle".to_string(),
                    },
                ));
            }
            "gyro-errors" => {
                let mut gamepad = GamepadInput::new().unwrap();
                let error = |gamepad: &mut GamepadInput, value: [f64; 3], time: f64| match gamepad
                    .gyro(value, time, true)
                {
                    Ok(()) => "ok",
                    Err(_) => "RangeError",
                };
                obs.push((
                    "nan-sample".to_string(),
                    error(&mut gamepad, [f64::NAN, 0.0, 0.0], 1000.0).to_string(),
                ));
                obs.push((
                    "neg-time".to_string(),
                    error(&mut gamepad, [0.0, 0.0, 0.0], -1.0).to_string(),
                ));
                obs.push((
                    "ok".to_string(),
                    error(&mut gamepad, [0.0, 0.0, 0.0], 1000.0).to_string(),
                ));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn gamepad_goldens() {
        for &case in gp_goldens::GP_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "gamepad case {}", case.name);
        }
    }
}
