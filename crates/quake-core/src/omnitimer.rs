// SPDX-License-Identifier: GPL-2.0-or-later
//! Portable timer stack with self-time accounting and bounded stamps.
//! Port of `src/core/omnitimer.ts`.

use quake_foundation::BoundedQueue;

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
