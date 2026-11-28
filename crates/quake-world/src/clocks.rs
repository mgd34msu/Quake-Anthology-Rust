// SPDX-License-Identifier: GPL-2.0-or-later
//! Source clock. Port of `src/world/session/clocks.ts`:
//! finite time validation, unit matching, and caller-supplied
//! timesteps. No renderer tick or protocol chooses the timestep.

use quake_contracts::time::{FrameContext, FramePhase, SourceTime};

/// `validateTime`.
pub fn validate_time(time: &SourceTime) {
    assert!(time.value().is_finite(), "Source time must be finite");
}

/// `sameTimeUnit`.
pub fn same_time_unit(left: &SourceTime, right: &SourceTime) {
    assert_eq!(
        std::mem::discriminant(left),
        std::mem::discriminant(right),
        "Source clocks need an explicit unit conversion"
    );
}

/// Source clock.
pub struct SourceClock {
    current: FrameContext,
}

impl SourceClock {
    /// Caller supplies the initial time.
    pub fn new(initial: SourceTime, frame: u64) -> Self {
        validate_time(&initial);
        SourceClock {
            current: FrameContext {
                frame,
                time: initial,
                elapsed: match initial {
                    SourceTime::Seconds(_) => SourceTime::seconds(0.0),
                    SourceTime::Milliseconds(_) => SourceTime::milliseconds(0.0),
                },
                phase: FramePhase::FrameEntry,
            },
        }
    }

    /// Current frame.
    pub fn frame(&self) -> &FrameContext {
        &self.current
    }

    /// Advances by the caller-supplied elapsed time.
    pub fn advance(&mut self, elapsed: SourceTime, phase: FramePhase) -> &FrameContext {
        validate_time(&elapsed);
        same_time_unit(&self.current.time, &elapsed);
        assert!(
            elapsed.value() >= 0.0,
            "Elapsed source time cannot be negative"
        );
        let time = match (self.current.time, elapsed) {
            (SourceTime::Seconds(current), SourceTime::Seconds(delta)) => {
                SourceTime::seconds(current + delta)
            }
            (SourceTime::Milliseconds(current), SourceTime::Milliseconds(delta)) => {
                SourceTime::milliseconds(current + delta)
            }
            _ => unreachable!("same_time_unit already checked"),
        };
        validate_time(&time);
        self.current = FrameContext {
            frame: self.current.frame + 1,
            time,
            elapsed,
            phase,
        };
        &self.current
    }

    /// Enters a frame phase.
    pub fn enter(&mut self, phase: FramePhase) -> &FrameContext {
        self.current.phase = phase;
        &self.current
    }
}
