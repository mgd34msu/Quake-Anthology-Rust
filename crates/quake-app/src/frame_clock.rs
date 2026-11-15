// SPDX-License-Identifier: GPL-2.0-or-later
//! Committed client frame clock.
//! Port of `src/app/bootstrap/frame-clock.ts` (`PresentationTime`).

/// A committed client frame clock, separate from transport wall timestamps.
#[derive(Clone, Copy, Debug, Default)]
pub struct PresentationTime {
    committed_milliseconds: Option<f64>,
}

impl PresentationTime {
    /// Create a fresh clock with no committed frame.
    pub fn new() -> Self {
        Self::default()
    }

    /// Commit one presentation frame.
    pub fn advance(
        &mut self,
        wall_milliseconds: f64,
        wall_elapsed_milliseconds: f64,
        presentation_elapsed_milliseconds: f64,
    ) {
        let base = self
            .committed_milliseconds
            .unwrap_or(wall_milliseconds - wall_elapsed_milliseconds);
        self.committed_milliseconds = Some(base + presentation_elapsed_milliseconds);
    }

    /// Committed milliseconds; errors before the first frame.
    pub fn milliseconds(&self) -> Result<f64, &'static str> {
        self.committed_milliseconds
            .ok_or("Presentation clock has no committed frame")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_before_first_frame() {
        let clock = PresentationTime::new();
        assert_eq!(
            clock.milliseconds(),
            Err("Presentation clock has no committed frame")
        );
    }

    #[test]
    fn first_frame_seeds_from_wall() {
        let mut clock = PresentationTime::new();
        // Wall 1000ms, elapsed 200ms -> base 800, presentation elapsed 16 -> 816.
        clock.advance(1000.0, 200.0, 16.0);
        assert_eq!(clock.milliseconds(), Ok(816.0));
    }

    #[test]
    fn subsequent_frames_accumulate() {
        let mut clock = PresentationTime::new();
        clock.advance(1000.0, 200.0, 16.0);
        // Later wall values are ignored once committed.
        clock.advance(5000.0, 0.0, 16.0);
        assert_eq!(clock.milliseconds(), Ok(832.0));
    }
}
