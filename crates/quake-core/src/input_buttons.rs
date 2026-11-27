// SPDX-License-Identifier: GPL-2.0-or-later
//! Kbutton state.
//! Port of `src/input/buttons.ts` (Quake `cl_input.c` kbutton state, with
//! Q2/Q3 millisecond sampling).

use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonTiming {
    Q1,
    Q2,
    Q3,
}

/// `cl_input.c` `kbutton_t` over named physical sources.
pub struct InputButton {
    sources: HashSet<String>,
    down_time: f64,
    milliseconds: f64,
    impulse_down: bool,
    impulse_up: bool,
}

impl Default for InputButton {
    fn default() -> Self {
        Self::new()
    }
}

impl InputButton {
    pub fn new() -> Self {
        Self {
            sources: HashSet::new(),
            down_time: 0.0,
            milliseconds: 0.0,
            impulse_down: false,
            impulse_up: false,
        }
    }

    pub fn active(&self) -> bool {
        !self.sources.is_empty()
    }

    pub fn pressed(&self) -> bool {
        self.impulse_down
    }

    pub fn down(&mut self, source: &str, time_milliseconds: f64) {
        if self.sources.contains(source) {
            return;
        }
        let was_active = self.active();
        self.sources.insert(source.to_string());
        if was_active {
            return;
        }
        self.down_time = time_milliseconds;
        self.impulse_down = true;
    }

    pub fn up(&mut self, source: &str, time_milliseconds: f64) {
        self.up_with_missing(source, time_milliseconds, 10.0);
    }

    pub fn up_with_missing(
        &mut self,
        source: &str,
        time_milliseconds: f64,
        missing_time_milliseconds: f64,
    ) {
        if !self.sources.remove(source) || self.active() {
            return;
        }
        self.milliseconds += if time_milliseconds == 0.0 {
            missing_time_milliseconds
        } else {
            (time_milliseconds - self.down_time).max(0.0)
        };
        self.impulse_up = true;
    }

    pub fn release(&mut self, time_milliseconds: f64) {
        let sources: Vec<String> = self.sources.iter().cloned().collect();
        for source in sources {
            self.up(&source, time_milliseconds);
        }
    }

    pub fn sample(
        &mut self,
        timing: ButtonTiming,
        now_milliseconds: f64,
        frame_milliseconds: f64,
    ) -> f64 {
        let result = match timing {
            ButtonTiming::Q1 => {
                if self.impulse_down && self.impulse_up {
                    if self.active() {
                        0.75
                    } else {
                        0.25
                    }
                } else if self.impulse_down {
                    if self.active() {
                        0.5
                    } else {
                        0.0
                    }
                } else if self.active() {
                    1.0
                } else {
                    0.0
                }
            }
            ButtonTiming::Q2 | ButtonTiming::Q3 => {
                if self.active() {
                    self.milliseconds += if self.down_time == 0.0 {
                        now_milliseconds
                    } else {
                        (now_milliseconds - self.down_time).max(0.0)
                    };
                    self.down_time = now_milliseconds;
                }
                let value = match timing {
                    ButtonTiming::Q3 => {
                        (self.milliseconds as f32 / frame_milliseconds as f32) as f64
                    }
                    _ => self.milliseconds / frame_milliseconds,
                };
                value.clamp(0.0, 1.0)
            }
        };
        self.milliseconds = 0.0;
        self.impulse_down = false;
        self.impulse_up = false;
        result
    }

    pub fn clear(&mut self) {
        self.sources.clear();
        self.milliseconds = 0.0;
        self.down_time = 0.0;
        self.impulse_down = false;
        self.impulse_up = false;
    }
}
