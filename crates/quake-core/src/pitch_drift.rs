// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 V_StartPitchDrift / V_DriftPitch. The source supplies grounded state
//! and the ideal pitch.
//! Port of `src/input/pitch-drift.ts`.

#[path = "pitch_goldens.rs"]
mod pitch_goldens;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchDriftState {
    pub grounded: bool,
    pub ideal_pitch: f64,
    pub disabled: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PitchDrift {
    stopped: bool,
    velocity: f64,
    moving_seconds: f64,
}

impl PitchDrift {
    pub fn new() -> Self {
        Self {
            stopped: true,
            velocity: 0.0,
            moving_seconds: 0.0,
        }
    }

    pub fn clear(&mut self) {
        self.stopped = true;
        self.velocity = 0.0;
        self.moving_seconds = 0.0;
    }

    pub fn sample(
        &mut self,
        pitch: f64,
        elapsed_milliseconds: f64,
        state: &PitchDriftState,
        manual: bool,
        start: bool,
        forward: f64,
        forward_threshold: f64,
        speed: f64,
        delay: f64,
    ) -> f64 {
        if manual {
            self.clear();
        } else if start && (self.stopped || self.velocity == 0.0) {
            self.stopped = false;
            self.velocity = speed;
            self.moving_seconds = 0.0;
        }
        if state.disabled || !state.grounded {
            self.moving_seconds = 0.0;
            self.velocity = 0.0;
            return pitch;
        }
        let seconds = elapsed_milliseconds / 1000.0;
        if self.stopped {
            self.moving_seconds = if manual || forward.abs() < forward_threshold {
                0.0
            } else {
                self.moving_seconds + seconds
            };
            if self.moving_seconds > delay {
                self.stopped = false;
                self.velocity = speed;
                self.moving_seconds = 0.0;
            }
            return pitch;
        }
        let delta = state.ideal_pitch - pitch;
        if delta == 0.0 {
            self.velocity = 0.0;
            return pitch;
        }
        let step = delta.abs().min(seconds * self.velocity);
        self.velocity += seconds * speed;
        if step == delta.abs() {
            self.velocity = 0.0;
        }
        pitch + delta.signum() * step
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

    fn run_case(case: &pitch_goldens::PitchCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        let grounded = PitchDriftState {
            grounded: true,
            ideal_pitch: 100.0,
            disabled: false,
        };
        match case.name {
            "drift-idle" => {
                let mut drift = PitchDrift::new();
                obs.push((
                    "initial".to_string(),
                    num(drift.sample(100.0, 16.0, &grounded, false, false, 0.5, 0.1, 500.0, 0.15)),
                ));
            }
            "drift-fall" => {
                let mut drift = PitchDrift::new();
                for index in 1..=10 {
                    let key = if index == 1 {
                        "moving-pos".to_string()
                    } else {
                        format!("moving-pos{index}")
                    };
                    obs.push((
                        key,
                        num(drift
                            .sample(50.0, 16.0, &grounded, false, false, 0.5, 0.1, 500.0, 0.15)),
                    ));
                }
            }
            "drift-manual-start-disabled" => {
                let mut drift = PitchDrift::new();
                obs.push((
                    "manual".to_string(),
                    num(drift.sample(50.0, 16.0, &grounded, true, true, 0.5, 0.1, 500.0, 0.15)),
                ));
                obs.push((
                    "start".to_string(),
                    num(drift.sample(50.0, 16.0, &grounded, false, true, 0.5, 0.1, 500.0, 0.15)),
                ));
                obs.push((
                    "moving".to_string(),
                    num(drift.sample(50.0, 16.0, &grounded, false, false, 0.5, 0.1, 500.0, 0.15)),
                ));
                obs.push((
                    "disabled".to_string(),
                    num(drift.sample(
                        50.0,
                        16.0,
                        &PitchDriftState {
                            disabled: true,
                            ..grounded
                        },
                        false,
                        false,
                        0.5,
                        0.1,
                        500.0,
                        0.15,
                    )),
                ));
                obs.push((
                    "ungrounded".to_string(),
                    num(drift.sample(
                        50.0,
                        16.0,
                        &PitchDriftState {
                            grounded: false,
                            ..grounded
                        },
                        false,
                        false,
                        0.5,
                        0.1,
                        500.0,
                        0.15,
                    )),
                ));
                obs.push((
                    "exact".to_string(),
                    num(drift.sample(100.0, 16.0, &grounded, false, false, 0.5, 0.1, 500.0, 0.15)),
                ));
                obs.push((
                    "down".to_string(),
                    num(drift.sample(150.0, 16.0, &grounded, false, false, 0.5, 0.1, 500.0, 0.15)),
                ));
            }
            "drift-threshold-slow" => {
                let mut drift = PitchDrift::new();
                obs.push((
                    "slow1".to_string(),
                    num(drift.sample(50.0, 100.0, &grounded, false, false, 0.05, 0.1, 500.0, 0.15)),
                ));
                obs.push((
                    "slow2".to_string(),
                    num(drift.sample(50.0, 100.0, &grounded, false, false, 0.05, 0.1, 500.0, 0.15)),
                ));
                obs.push((
                    "slow3".to_string(),
                    num(drift.sample(50.0, 100.0, &grounded, false, false, 0.05, 0.1, 500.0, 0.15)),
                ));
                obs.push((
                    "fast".to_string(),
                    num(drift.sample(50.0, 200.0, &grounded, false, false, 0.0, 0.1, 800.0, 0.3)),
                ));
                obs.push((
                    "custom-speed-direct".to_string(),
                    num(drift.sample(50.0, 16.0, &grounded, false, true, 0.5, 0.1, 100.0, 0.15)),
                ));
                obs.push((
                    "custom-speed-moving".to_string(),
                    num(drift.sample(50.0, 16.0, &grounded, false, false, 0.5, 0.1, 100.0, 0.15)),
                ));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn pitch_drift_goldens() {
        for &case in pitch_goldens::PITCH_CASES {
            if !case.name.starts_with("drift-") {
                continue;
            }
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "pitch case {}", case.name);
        }
    }
}
