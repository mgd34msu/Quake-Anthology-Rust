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

/// Authentic `WinQuake/cl_input.c` `kbutton_t` with `down[2]` dual-key hold semantics:
/// holding two keys bound to the same `+action` and releasing one keeps the action held!
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KButton {
    /// Two key slots (`kbutton_t::down[2]`). `0` denotes an empty slot.
    pub down: [i32; 2],
    /// Timestamp (ms) when the action transitioned from up to down.
    pub downtime: u32,
    /// Accumulated held milliseconds within the current frame.
    pub msec: u32,
    /// Bit 0 = currently held, bit 1 = impulse down this frame, bit 2 = impulse up this frame.
    pub state: u8,
}

impl KButton {
    pub const fn new() -> Self {
        Self {
            down: [0, 0],
            downtime: 0,
            msec: 0,
            state: 0,
        }
    }

    pub fn is_down(&self) -> bool {
        (self.state & 1) != 0
    }

    /// `KeyDown` in `WinQuake/cl_input.c`: registers `key` in `down[0]` or `down[1]`.
    pub fn key_down(&mut self, key: i32, time_ms: u32) {
        let k = if key == 0 { -1 } else { key };
        if k == self.down[0] || k == self.down[1] {
            return;
        }
        if self.down[0] == 0 {
            self.down[0] = k;
        } else if self.down[1] == 0 {
            self.down[1] = k;
        } else {
            return;
        }
        if (self.state & 1) != 0 {
            return;
        }
        self.downtime = time_ms;
        self.state |= 1 + 2;
    }

    /// `KeyUp` in `WinQuake/cl_input.c`: clears `key` from `down[0]`/`down[1]`;
    /// if the other key is STILL held, the button remains held!
    pub fn key_up(&mut self, key: i32, time_ms: u32) {
        if key == 0 {
            self.down[0] = 0;
            self.down[1] = 0;
            self.state = 4;
            return;
        }
        if self.down[0] == key {
            self.down[0] = 0;
        } else if self.down[1] == key {
            self.down[1] = 0;
        } else {
            return;
        }
        if self.down[0] != 0 || self.down[1] != 0 {
            // Another bound key is still held down!
            return;
        }
        if (self.state & 1) == 0 {
            return;
        }
        if time_ms > self.downtime {
            self.msec = self.msec.saturating_add(time_ms - self.downtime);
        }
        self.state &= !1;
        self.state |= 4;
    }

    /// `CL_KeyState` in `WinQuake/cl_input.c`: returns the fraction `[0.0, 1.0]`
    /// of the frame the button was held, then clears impulse bits.
    pub fn key_state_q1(&mut self) -> f32 {
        let impulse_down = (self.state & 2) != 0;
        let impulse_up = (self.state & 4) != 0;
        let down = (self.state & 1) != 0;
        let val = if impulse_down && !impulse_up {
            if down {
                0.5
            } else {
                0.0
            }
        } else if impulse_up && !impulse_down {
            0.0
        } else if !impulse_down && !impulse_up {
            if down {
                1.0
            } else {
                0.0
            }
        } else if down {
            0.75
        } else {
            0.25
        };
        self.state &= 1;
        self.msec = 0;
        val
    }

    pub fn clear(&mut self) {
        self.down = [0, 0];
        self.downtime = 0;
        self.msec = 0;
        self.state = 0;
    }
}
