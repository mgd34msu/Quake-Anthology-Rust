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
