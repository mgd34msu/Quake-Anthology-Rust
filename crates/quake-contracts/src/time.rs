// SPDX-License-Identifier: GPL-2.0-or-later
//! Source clocks retain their units; conversion is explicit.
//! Port of `src/contracts/time.ts`.

use crate::identity::{ActorId, ProviderId};

#[derive(Clone, Debug, PartialEq)]
pub enum ClockProfile {
    Q1Netquake {
        minimum_frame_seconds: f64,
        maximum_frame_seconds: f64,
        fixed_frame_seconds: Option<f64>,
    },
    Q1Quakeworld {
        maximum_command_milliseconds: u32,
    },
    Q2Classic {
        frame_milliseconds: u32,
    },
    Q2Rerelease {
        frame_milliseconds: u32,
    },
    Q3 {
        server_frame_milliseconds: u32,
        fixed_movement_milliseconds: Option<u32>,
        maximum_command_milliseconds: u32,
    },
}

impl Default for ClockProfile {
    fn default() -> Self {
        Self::Q1Netquake {
            minimum_frame_seconds: 0.001,
            maximum_frame_seconds: 0.1,
            fixed_frame_seconds: None,
        }
    }
}

/// Source clocks retain their units; conversion is explicit at a provider boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceTime {
    Seconds(f64),
    Milliseconds(f64),
}

impl SourceTime {
    pub fn seconds(value: f64) -> Self {
        SourceTime::Seconds(value)
    }
    pub fn milliseconds(value: f64) -> Self {
        SourceTime::Milliseconds(value)
    }
    pub fn value(&self) -> f64 {
        match self {
            SourceTime::Seconds(v) => *v,
            SourceTime::Milliseconds(v) => *v,
        }
    }
    pub fn to_seconds(&self) -> f64 {
        match self {
            SourceTime::Seconds(v) => *v,
            SourceTime::Milliseconds(v) => v / 1000.0,
        }
    }
    pub fn to_milliseconds(&self) -> f64 {
        match self {
            SourceTime::Seconds(v) => v * 1000.0,
            SourceTime::Milliseconds(v) => *v,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramePhase {
    FrameEntry,
    ClientCommand,
    EntityPrethink,
    EntityPhysics,
    EntityThink,
    ClientEndFrame,
    FrameExit,
}

#[derive(Clone, Debug)]
pub enum FrameOrdering {
    Native { clock: ClockProfile },
    Mixed { providers: Vec<ProviderId> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameContext {
    pub frame: u64,
    pub time: SourceTime,
    pub elapsed: SourceTime,
    pub phase: FramePhase,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InvocationOrder {
    pub provider: ProviderId,
    pub actor: ActorId,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkBoundary {
    BeforePhysics,
    DuringPhysics,
    AfterPhysics,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThinkTiming {
    pub execution_provider: Option<ProviderId>,
    pub due: SourceTime,
    pub boundary: ThinkBoundary,
    pub order: InvocationOrder,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_units_convert_explicitly() {
        assert_eq!(SourceTime::Seconds(1.5).to_milliseconds(), 1500.0);
        assert_eq!(SourceTime::Milliseconds(1500.0).to_seconds(), 1.5);
    }
}

/// `copyTime`
pub fn copy_time(time: SourceTime) -> SourceTime {
    time
}

/// `validateTime`
pub fn validate_time(time: SourceTime) -> Result<(), String> {
    if time.value().is_finite() {
        Ok(())
    } else {
        Err("Source time must be finite".to_string())
    }
}

/// `sameTimeUnit`
pub fn same_time_unit(left: SourceTime, right: SourceTime) -> Result<(), String> {
    if std::mem::discriminant(&left) == std::mem::discriminant(&right) {
        Ok(())
    } else {
        Err("Source clocks need an explicit unit conversion".to_string())
    }
}

/// `copyFrame`
pub fn copy_frame(frame: &FrameContext) -> FrameContext {
    FrameContext {
        frame: frame.frame,
        time: copy_time(frame.time),
        elapsed: copy_time(frame.elapsed),
        phase: frame.phase,
    }
}

/// `SourceClock`: the caller supplies its source timestep; no renderer
/// tick or protocol chooses it.
#[derive(Clone, Debug)]
pub struct SourceClock {
    current: FrameContext,
}

impl SourceClock {
    pub fn new(initial: SourceTime) -> Result<Self, String> {
        Self::with_frame(initial, 0)
    }

    pub fn with_frame(initial: SourceTime, frame: u64) -> Result<Self, String> {
        validate_time(initial)?;
        let elapsed = match initial {
            SourceTime::Seconds(_) => SourceTime::Seconds(0.0),
            SourceTime::Milliseconds(_) => SourceTime::Milliseconds(0.0),
        };
        Ok(Self {
            current: FrameContext { frame, time: initial, elapsed, phase: FramePhase::FrameEntry },
        })
    }

    pub fn frame(&self) -> &FrameContext {
        &self.current
    }

    pub fn advance(&mut self, elapsed: SourceTime) -> Result<FrameContext, String> {
        self.advance_phase(elapsed, FramePhase::FrameEntry)
    }

    pub fn advance_phase(&mut self, elapsed: SourceTime, phase: FramePhase) -> Result<FrameContext, String> {
        validate_time(elapsed)?;
        same_time_unit(self.current.time, elapsed)?;
        if elapsed.value() < 0.0 {
            return Err("Elapsed source time cannot be negative".to_string());
        }
        let time = match (self.current.time, elapsed) {
            (SourceTime::Seconds(value), SourceTime::Seconds(step)) => SourceTime::Seconds(value + step),
            (SourceTime::Milliseconds(value), SourceTime::Milliseconds(step)) => SourceTime::Milliseconds(value + step),
            _ => unreachable!("same-time-unit check passed"),
        };
        validate_time(time)?;
        let frame = self.current.frame.checked_add(1).ok_or("Frame counter exhausted")?;
        self.current = FrameContext { frame, time, elapsed, phase };
        Ok(self.current.clone())
    }

    pub fn enter(&mut self, phase: FramePhase) -> FrameContext {
        self.current = FrameContext { phase, ..self.current.clone() };
        self.current.clone()
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;

    #[test]
    fn clock_advances_with_unit_checks() {
        let mut clock = SourceClock::new(SourceTime::seconds(1.0)).unwrap();
        assert_eq!(clock.frame().frame, 0);
        assert!(clock.advance(SourceTime::milliseconds(5.0)).is_err());
        let advanced = clock.advance(SourceTime::seconds(0.5)).unwrap();
        assert_eq!(advanced.frame, 1);
        assert_eq!(advanced.time, SourceTime::seconds(1.5));
        assert!(clock.advance(SourceTime::seconds(-0.1)).is_err());
    }

    #[test]
    fn clock_rejects_nonfinite() {
        assert!(SourceClock::new(SourceTime::seconds(f64::NAN)).is_err());
        assert!(same_time_unit(SourceTime::seconds(1.0), SourceTime::milliseconds(1.0)).is_err());
        assert!(validate_time(SourceTime::milliseconds(f64::INFINITY)).is_err());
    }
}
