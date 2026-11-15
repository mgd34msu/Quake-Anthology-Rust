// SPDX-License-Identifier: GPL-2.0-or-later
//! Loading state.
//! Port of `src/app/bootstrap/loading.ts` (`serviceLoading`):
//! the frame/deadline state of an asynchronous load.

/// `LoadingState` in `src/app/bootstrap/loading.ts`.
#[derive(Clone, Debug, Default)]
pub struct LoadingState {
    pub complete: bool,
    pub frame_pending: bool,
    pub failed: bool,
}

impl LoadingState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Next-frame handshake.
    pub fn next_frame(&mut self) -> bool {
        if self.failed {
            return false;
        }
        self.frame_pending = true;
        true
    }

    pub fn frame_ready(&mut self) -> bool {
        let ready = self.frame_pending;
        self.frame_pending = false;
        ready
    }

    pub fn fail(&mut self) {
        self.failed = true;
        self.complete = true;
    }

    pub fn complete(&mut self) {
        self.complete = true;
        self.frame_pending = false;
    }

    /// Maximum wait between service beats (idle heartbeat 50 ms).
    pub const SERVICE_INTERVAL_MS: u64 = 50;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_state() {
        let mut state = LoadingState::new();
        assert!(!state.complete);
        assert!(state.next_frame());
        assert!(state.frame_ready());
        assert!(!state.frame_ready());
        state.complete();
        assert!(state.complete);
        let mut state = LoadingState::new();
        state.fail();
        assert!(!state.next_frame());
        assert!(state.failed);
    }
}
