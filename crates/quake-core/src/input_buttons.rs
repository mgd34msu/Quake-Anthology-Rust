// SPDX-License-Identifier: GPL-2.0-or-later
//! Kbutton state.
//! Port of `src/input/buttons.ts` (Quake `cl_input.c` kbutton state, with
//! Q2/Q3 millisecond sampling).

use std::collections::HashSet;

#[path = "inputbtn_goldens.rs"]
mod inputbtn_goldens;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn num(value: f64) -> String {
        if value == 0.0 {
            return "0".to_string();
        }
        format!("{value}")
    }

    fn run_case(case: &inputbtn_goldens::InputBtnCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        let mut btn = InputButton::new();
        match case.name {
            "q1-press-hold" => {
                btn.down("kbd", 0.0);
                obs.push(("active".to_string(), btn.active().to_string()));
                obs.push(("pressed".to_string(), btn.pressed().to_string()));
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q1, 10.0, 10.0)),
                ));
                obs.push((
                    "s2".to_string(),
                    num(btn.sample(ButtonTiming::Q1, 20.0, 10.0)),
                ));
            }
            "q1-transient" => {
                btn.down("kbd", 1.0);
                btn.up("kbd", 2.0);
                obs.push(("active".to_string(), btn.active().to_string()));
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q1, 3.0, 1.0)),
                ));
                obs.push((
                    "s2".to_string(),
                    num(btn.sample(ButtonTiming::Q1, 4.0, 1.0)),
                ));
            }
            "q1-repress" => {
                btn.down("a", 0.0);
                btn.up("a", 1.0);
                btn.down("a", 2.0);
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q1, 3.0, 1.0)),
                ));
            }
            "q2-unclamped" => {
                btn.down("s", 100.0);
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 140.0, 16.0)),
                ));
                btn.up("s", 150.0);
                obs.push((
                    "s2".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 999.0, 16.0)),
                ));
                obs.push((
                    "s3".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 1000.0, 16.0)),
                ));
            }
            "q2-vs-q3-fraction" => {
                btn.down("s", 0.0);
                obs.push((
                    "q2".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 1.0, 3.0)),
                ));
            }
            "q3-fround" => {
                btn.down("s", 0.0);
                obs.push((
                    "q3".to_string(),
                    num(btn.sample(ButtonTiming::Q3, 1.0, 3.0)),
                ));
            }
            "missing-time" => {
                btn.down("s", 5.0);
                btn.up("s", 0.0);
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 999.0, 40.0)),
                ));
            }
            "backwards-clock" => {
                btn.down("s", 100.0);
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 50.0, 10.0)),
                ));
                obs.push((
                    "s2".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 70.0, 10.0)),
                ));
                obs.push((
                    "s3".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 90.0, 10.0)),
                ));
            }
            "negative-delta" => {
                btn.down("s", 100.0);
                btn.up("s", 50.0);
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 999.0, 10.0)),
                ));
            }
            "clear" => {
                btn.down("a", 1.0);
                btn.down("b", 2.0);
                btn.clear();
                obs.push(("active".to_string(), btn.active().to_string()));
                obs.push(("pressed".to_string(), btn.pressed().to_string()));
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 100.0, 10.0)),
                ));
                obs.push((
                    "s2".to_string(),
                    num(btn.sample(ButtonTiming::Q1, 100.0, 10.0)),
                ));
            }
            "double-down" => {
                btn.down("s", 5.0);
                btn.down("s", 10.0);
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 25.0, 10.0)),
                ));
            }
            "multi-source" => {
                btn.down("a", 0.0);
                btn.down("b", 5.0);
                btn.up("a", 10.0);
                obs.push((
                    "after-first".to_string(),
                    num(btn.sample(ButtonTiming::Q1, 11.0, 1.0)),
                ));
                btn.up("b", 12.0);
                obs.push((
                    "s2".to_string(),
                    num(btn.sample(ButtonTiming::Q1, 13.0, 1.0)),
                ));
            }
            "release-all" => {
                btn.down("a", 0.0);
                btn.down("b", 3.0);
                btn.release(9.0);
                obs.push(("active".to_string(), btn.active().to_string()));
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q1, 10.0, 1.0)),
                ));
            }
            "release-sampled" => {
                btn.down("a", 0.0);
                btn.down("b", 3.0);
                btn.release(9.0);
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q2, 10.0, 3.0)),
                ));
            }
            "q3-retain" => {
                btn.down("s", 0.0);
                obs.push((
                    "s1".to_string(),
                    num(btn.sample(ButtonTiming::Q3, 100.0, 100.0)),
                ));
                obs.push((
                    "s2".to_string(),
                    num(btn.sample(ButtonTiming::Q3, 115.0, 100.0)),
                ));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn inputbtn_goldens() {
        for &case in inputbtn_goldens::INPUTBTN_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "inputbtn case {}", case.name);
        }
    }
}
