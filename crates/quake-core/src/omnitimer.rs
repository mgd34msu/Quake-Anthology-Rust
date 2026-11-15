// SPDX-License-Identifier: GPL-2.0-or-later
//! Portable timer stack with self-time accounting and bounded stamps.
//! Port of `src/core/omnitimer.ts`.

use quake_foundation::BoundedQueue;

#[path = "omni_goldens.rs"]
mod omni_goldens;

/// Aggregated timing report row.
#[derive(Clone, Debug, PartialEq)]
pub struct TimerReport {
    pub name: String,
    pub calls: u64,
    pub total_milliseconds: f64,
    pub self_milliseconds: f64,
    pub maximum_milliseconds: f64,
}

/// One retained stamp.
#[derive(Clone, Debug, PartialEq)]
pub struct TimerStamp {
    pub name: String,
    pub milliseconds: f64,
}

struct ActiveTimer {
    name: String,
    start: f64,
    children: f64,
}

#[derive(Default)]
struct Aggregate {
    calls: u64,
    total_milliseconds: f64,
    self_milliseconds: f64,
    maximum_milliseconds: f64,
}

/// Portable replacement for Q3's optional macOS OmniTimer stack and stamp lists.
pub struct OmniTimer<C: Fn() -> f64> {
    clock: C,
    stack: Vec<ActiveTimer>,
    totals: Vec<(String, Aggregate)>,
    stamps: BoundedQueue<TimerStamp>,
    epoch: f64,
    active: bool,
}

impl<C: Fn() -> f64> OmniTimer<C> {
    /// Panics if `stamp_capacity` is 0, mirroring the TS `RangeError`.
    pub fn new(clock: C, stamp_capacity: usize) -> Self {
        assert!(stamp_capacity >= 1, "Invalid timer stamp capacity");
        let epoch = clock();
        Self {
            clock,
            stack: Vec::new(),
            totals: Vec::new(),
            stamps: BoundedQueue::new(stamp_capacity),
            epoch,
            active: false,
        }
    }

    pub fn enabled(&self) -> bool {
        self.active
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if !self.stack.is_empty() {
            panic!("Cannot change timer mode inside an active scope");
        }
        self.active = enabled;
    }

    pub fn push(&mut self, name: &str) {
        if self.active {
            self.stack.push(ActiveTimer {
                name: name.to_string(),
                start: (self.clock)(),
                children: 0.0,
            });
        }
    }

    pub fn pop(&mut self) {
        if !self.active {
            return;
        }
        let item = self.stack.pop().expect("Unbalanced timer pop");
        let elapsed = ((self.clock)() - item.start).max(0.0);
        if let Some(parent) = self.stack.last_mut() {
            parent.children += elapsed;
        }
        let aggregate = match self.totals.iter_mut().find(|(name, _)| *name == item.name) {
            Some((_, aggregate)) => aggregate,
            None => {
                self.totals.push((item.name, Aggregate::default()));
                let (_, aggregate) = self.totals.last_mut().expect("just pushed");
                aggregate
            }
        };
        aggregate.calls += 1;
        aggregate.total_milliseconds += elapsed;
        aggregate.self_milliseconds += (elapsed - item.children).max(0.0);
        aggregate.maximum_milliseconds = aggregate.maximum_milliseconds.max(elapsed);
    }

    pub fn measure<T>(&mut self, name: &str, operation: impl FnOnce() -> T) -> T {
        self.push(name);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation));
        self.pop();
        match outcome {
            Ok(value) => value,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    pub fn stamp(&mut self, name: &str) {
        if !self.active {
            return;
        }
        self.stamps.push(TimerStamp {
            name: name.to_string(),
            milliseconds: (self.clock)() - self.epoch,
        });
    }

    pub fn report(&self) -> Vec<TimerReport> {
        self.totals
            .iter()
            .map(|(name, aggregate)| TimerReport {
                name: name.clone(),
                calls: aggregate.calls,
                total_milliseconds: aggregate.total_milliseconds,
                self_milliseconds: aggregate.self_milliseconds,
                maximum_milliseconds: aggregate.maximum_milliseconds,
            })
            .collect()
    }

    pub fn stamps(&self) -> Vec<TimerStamp> {
        self.stamps.to_vec()
    }

    pub fn reset(&mut self) {
        if !self.stack.is_empty() {
            panic!("Cannot reset timers inside an active scope");
        }
        self.totals.clear();
        self.stamps.clear();
        self.epoch = (self.clock)();
    }

    pub fn format(&self) -> String {
        let mut out = String::from("name\tcalls\ttotal_ms\tself_ms\tmax_ms\n");
        for row in self.report() {
            out.push_str(&format!(
                "{}\t{}\t{:.3}\t{:.3}\t{:.3}\n",
                row.name,
                row.calls,
                row.total_milliseconds,
                row.self_milliseconds,
                row.maximum_milliseconds
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    fn num(value: f64) -> String {
        format!("{value}")
    }

    fn report_str(timer: &OmniTimer<impl Fn() -> f64>) -> String {
        timer
            .report()
            .iter()
            .map(|row| {
                format!(
                    "{}|{}|{}|{}|{}",
                    row.name,
                    row.calls,
                    num(row.total_milliseconds),
                    num(row.self_milliseconds),
                    num(row.maximum_milliseconds)
                )
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    fn stamps_str(timer: &OmniTimer<impl Fn() -> f64>) -> String {
        timer
            .stamps()
            .iter()
            .map(|stamp| format!("{}@{}", stamp.name, num(stamp.milliseconds)))
            .collect::<Vec<_>>()
            .join(";")
    }

    fn panic_text(payload: Box<dyn std::any::Any + Send>) -> String {
        if let Some(text) = payload.downcast_ref::<&str>() {
            (*text).to_string()
        } else if let Some(text) = payload.downcast_ref::<String>() {
            text.clone()
        } else {
            "panic".to_string()
        }
    }

    fn run_case(case: &omni_goldens::OmniCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "nested-stamps-reset" => {
                let now = Rc::new(Cell::new(0.0));
                let clock_cell = Rc::clone(&now);
                let mut timer = OmniTimer::new(move || clock_cell.get(), 2);
                timer.set_enabled(true);
                timer.push("frame");
                now.set(2.0);
                timer.push("render");
                now.set(5.0);
                timer.pop();
                now.set(7.0);
                timer.pop();
                obs.push(("report".to_string(), report_str(&timer)));
                timer.push("error");
                now.set(9.0);
                let thrown = match std::panic::catch_unwind(|| panic!("failure")) {
                    Ok(_) => "none".to_string(),
                    Err(payload) => panic_text(payload),
                };
                timer.pop();
                obs.push(("thrown".to_string(), thrown));
                obs.push(("after-error".to_string(), report_str(&timer)));
                for name in ["first", "second", "third"] {
                    timer.stamp(name);
                }
                obs.push(("stamps".to_string(), stamps_str(&timer)));
                timer.reset();
                obs.push(("after-reset".to_string(), report_str(&timer)));
                let pop_error = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    timer.pop();
                })) {
                    Ok(_) => "none".to_string(),
                    Err(payload) => panic_text(payload),
                };
                obs.push(("pop-error".to_string(), pop_error));
            }
            "disabled-noop" => {
                let mut timer = OmniTimer::new(|| 0.0, 4);
                timer.push("x");
                timer.pop();
                timer.stamp("x");
                obs.push(("report".to_string(), report_str(&timer)));
                obs.push(("stamps".to_string(), stamps_str(&timer)));
                obs.push(("enabled".to_string(), timer.enabled().to_string()));
            }
            "scope-guards" => {
                let mut timer = OmniTimer::new(|| 0.0, 4);
                timer.set_enabled(true);
                let mut guard = String::new();
                timer.push("outer");
                if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    timer.set_enabled(false);
                })) {
                    guard = panic_text(payload);
                }
                if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    timer.reset();
                })) {
                    guard.push_str(";;");
                    guard.push_str(&panic_text(payload));
                }
                timer.pop();
                obs.push(("guard".to_string(), guard));
            }
            "backwards-and-epoch" => {
                let now = Rc::new(Cell::new(10.0));
                let clock_cell = Rc::clone(&now);
                let mut timer = OmniTimer::new(move || clock_cell.get(), 4096);
                timer.set_enabled(true);
                timer.measure("backwards", || {
                    now.set(3.0);
                });
                timer.measure("backwards", || {
                    now.set(8.0);
                });
                timer.stamp("s1");
                now.set(20.0);
                timer.stamp("s2");
                let report = report_str(&timer);
                let formatted = timer.format().replace('\t', "\\t").replace('\n', "\\n");
                timer.reset();
                now.set(25.0);
                timer.stamp("s3");
                obs.push(("report".to_string(), report));
                obs.push(("format-esc".to_string(), formatted));
                obs.push(("stamps".to_string(), stamps_str(&timer)));
            }
            "invalid-capacity" => {
                let outcome = std::panic::catch_unwind(|| OmniTimer::new(|| 0.0, 0));
                let message = match outcome {
                    Ok(_) => "none".to_string(),
                    Err(payload) => panic_text(payload),
                };
                obs.push(("error".to_string(), message));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn omni_goldens() {
        for &case in omni_goldens::OMNI_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "omni case {}", case.name);
        }
    }
}
