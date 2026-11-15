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
        assert!(elapsed.value() >= 0.0, "Elapsed source time cannot be negative");
        let time = match (self.current.time, elapsed) {
            (SourceTime::Seconds(current), SourceTime::Seconds(delta)) => SourceTime::seconds(current + delta),
            (SourceTime::Milliseconds(current), SourceTime::Milliseconds(delta)) => {
                SourceTime::milliseconds(current + delta)
            }
            _ => unreachable!("same_time_unit already checked"),
        };
        validate_time(&time);
        self.current = FrameContext { frame: self.current.frame + 1, time, elapsed, phase };
        &self.current
    }

    /// Enters a frame phase.
    pub fn enter(&mut self, phase: FramePhase) -> &FrameContext {
        self.current.phase = phase;
        &self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_accumulates_time_and_frames() {
        let mut clock = SourceClock::new(SourceTime::milliseconds(100.0), 0);
        let frame = clock.advance(SourceTime::milliseconds(16.0), FramePhase::FrameEntry);
        assert_eq!(frame.frame, 1);
        assert_eq!(frame.time.value(), 116.0);
        assert_eq!(frame.elapsed.value(), 16.0);
        let frame = clock.advance(SourceTime::milliseconds(16.0), FramePhase::EntityThink);
        assert_eq!(frame.frame, 2);
        assert_eq!(frame.phase, FramePhase::EntityThink);
    }

    #[test]
    #[should_panic(expected = "Source clocks need an explicit unit conversion")]
    fn unit_mismatch_panics() {
        let mut clock = SourceClock::new(SourceTime::milliseconds(0.0), 0);
        clock.advance(SourceTime::seconds(1.0), FramePhase::FrameEntry);
    }

    #[test]
    #[should_panic(expected = "Elapsed source time cannot be negative")]
    fn negative_elapsed_panics() {
        let mut clock = SourceClock::new(SourceTime::milliseconds(0.0), 0);
        clock.advance(SourceTime::milliseconds(-1.0), FramePhase::FrameEntry);
    }

    #[test]
    #[should_panic(expected = "Source time must be finite")]
    fn nonfinite_initial_panics() {
        SourceClock::new(SourceTime::milliseconds(f64::NAN), 0);
    }

    #[test]
    fn enter_keeps_time_unchanged() {
        let mut clock = SourceClock::new(SourceTime::milliseconds(50.0), 3);
        let frame = clock.enter(FramePhase::ClientEndFrame);
        assert_eq!(frame.phase, FramePhase::ClientEndFrame);
        assert_eq!(frame.time.value(), 50.0);
        assert_eq!(frame.frame, 3);
    }
}
