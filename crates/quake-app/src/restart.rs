// SPDX-License-Identifier: GPL-2.0-or-later
//! Restart controls.
//! Port of `src/settings/restart.ts` (`RestartControls`):
//! deduped bounded queue (capacity 4) with an active-operation
//! guard, drained in request order. Async service restarts are
//! caller-provided callbacks.

use std::collections::VecDeque;

/// Restart kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartKind {
    Video,
    Input,
    Audio,
}

impl RestartKind {
    pub fn command_name(&self) -> &'static str {
        match self {
            RestartKind::Video => "vid_restart",
            RestartKind::Input => "in_restart",
            RestartKind::Audio => "snd_restart",
        }
    }
}

/// Deduped restart request queue.
pub struct RestartControls {
    pending: VecDeque<RestartKind>,
    running: bool,
    #[allow(dead_code)]
    latch_only: Vec<String>,
}

impl RestartControls {
    pub fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            running: false,
            latch_only: Vec::new(),
        }
    }

    /// Record a request; duplicates and overflow beyond the
    /// bounded queue drop silently.
    pub fn request(&mut self, kind: RestartKind) {
        if self.pending.iter().any(|pending| *pending == kind) || self.pending.len() >= 4 {
            return;
        }
        self.pending.push_back(kind);
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Drain in request order; `apply` observes each kind's
    /// latched cvars before its restart callback runs.
    pub fn drain(
        &mut self,
        services: &mut dyn FnMut(RestartKind),
        latched: &mut dyn FnMut(RestartKind),
    ) -> Result<(), String> {
        if self.running {
            return Err("Restart controls already have an active operation".to_string());
        }
        self.running = true;
        while let Some(kind) = self.pending.pop_front() {
            latched(kind);
            services(kind);
        }
        self.running = false;
        Ok(())
    }

    /// Command names this control registers.
    pub fn command_names() -> [&'static str; 3] {
        ["vid_restart", "in_restart", "snd_restart"]
    }
}

impl Default for RestartControls {
    fn default() -> Self {
        Self::new()
    }
}
