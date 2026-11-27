// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 V_StartPitchDrift / V_DriftPitch. The source supplies grounded state
//! and the ideal pitch.
//! Port of `src/input/pitch-drift.ts`.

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
