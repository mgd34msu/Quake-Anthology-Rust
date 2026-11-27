// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod message routing state.
//! Port of `src/compat/qc/mod-messages.ts` (`QcModMessages`):
//! routed-message state for the broadcast codec, signon queueing
//! with per-client cursors, client admission/retirement, and
//! capture/restore of the message + local-message state.
//! The live engine (presentation/bodies/events) answers through
//! the `MessageEngine` seam.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::ActorId;

/// Queued routed message (`QcRoutedMessage` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct QueuedMessage {
    pub kind: &'static str,
    pub actor: Option<ActorId>,
}

/// Message-engine seam (`ModHostServices.engine` legs).
pub struct MessageEngine {
    /// `client(actor)` gate.
    pub client: Box<dyn Fn(&ActorId) -> bool>,
    /// `players()` recipient list.
    pub players: Box<dyn Fn() -> Vec<ActorId>>,
    /// `local.admit(actor)`.
    pub local_admit: Box<dyn Fn(&ActorId)>,
    /// `local.retire(actor)`.
    pub local_retire: Box<dyn Fn(&ActorId)>,
    /// Present one message to one target.
    pub present: Box<dyn Fn(&QueuedMessage, Option<&ActorId>)>,
}

/// `QcModMessages` state: signon queue + admission cursors.
#[derive(Clone, Debug, Default)]
pub struct QcModMessages {
    signon: Vec<QueuedMessage>,
    admitted: HashMap<ActorId, usize>,
    publishes_kills: bool,
    // Captured message-codec state (see capture/restore).
    buffer_bytes: Vec<u8>,
    buffer_overflowed: bool,
    signon_buffers: usize,
    baseline: Vec<u8>,
    client_messages: HashMap<ActorId, Vec<u8>>,
}

impl QcModMessages {
    pub fn new(publishes_kills: bool) -> Self {
        Self {
            publishes_kills,
            signon_buffers: 1,
            ..Self::default()
        }
    }

    pub fn publishes_kills(&self) -> bool {
        self.publishes_kills
    }

    /// `route` signon leg: queue and start delivery.
    pub fn queue_signon(&mut self, entries: &[QueuedMessage]) {
        self.signon.extend(entries.iter().cloned());
    }

    /// `admit`: replay signon entries from the cursor.
    pub fn admit(&mut self, actor: &ActorId, engine: &MessageEngine) {
        (engine.local_admit)(actor);
        let cursor = self.admitted.get(actor).copied().unwrap_or(0);
        for entry in self.signon.iter().skip(cursor) {
            (engine.present)(entry, Some(actor));
        }
        self.admitted.insert(actor.clone(), self.signon.len());
    }

    /// `start`: admit every current player.
    pub fn start(&mut self, engine: &MessageEngine) {
        for actor in (engine.players)() {
            self.admit(&actor, engine);
        }
    }

    /// `retireClient`: drop local state and the cursor.
    pub fn retire_client(&mut self, actor: &ActorId, engine: &MessageEngine) {
        (engine.local_retire)(actor);
        self.admitted.remove(actor);
    }

    /// `players` fallback chain (clients, else presentation).
    pub fn resolve_players(
        clients: Option<Vec<ActorId>>,
        presentation: Vec<ActorId>,
    ) -> Vec<ActorId> {
        clients.unwrap_or(presentation)
    }

    /// Monster-kill publication gate: borrowers never publish.
    pub fn kill_published(&self, is_monster_killed: bool) -> bool {
        !is_monster_killed || self.publishes_kills
    }

    pub fn signon_len(&self) -> usize {
        self.signon.len()
    }

    pub fn admitted_cursor(&self, actor: &ActorId) -> Option<usize> {
        self.admitted.get(actor).copied()
    }

    /// Codec-state capture (`capture` leg).
    pub fn capture(&self) -> MessageCapture {
        MessageCapture {
            buffer: self.buffer_bytes.clone(),
            overflowed: self.buffer_overflowed,
            signon_buffers: self.signon_buffers,
            baseline: self.baseline.clone(),
            clients: self.client_messages.clone(),
            signon: self.signon.clone(),
            admitted: self.admitted.clone(),
        }
    }

    /// Codec-state restore (`restore` leg) with cursor checks.
    pub fn restore(&mut self, capture: MessageCapture) -> Result<(), String> {
        if capture.signon_buffers > 7 {
            return Err("invalid signon buffer count".to_string());
        }
        for (actor, cursor) in &capture.admitted {
            if *cursor > capture.signon.len() {
                return Err("Invalid component signon cursor".to_string());
            }
            let _ = actor;
        }
        self.buffer_bytes = capture.buffer;
        self.buffer_overflowed = capture.overflowed;
        self.signon_buffers = capture.signon_buffers;
        self.baseline = capture.baseline;
        self.client_messages = capture.clients;
        self.signon = capture.signon;
        self.admitted = capture.admitted;
        Ok(())
    }

    pub fn close(&mut self) {
        self.signon.clear();
        self.admitted.clear();
    }
}

/// Captured message state (`QcModMessages.capture`).
#[derive(Clone, Debug, Default)]
pub struct MessageCapture {
    pub buffer: Vec<u8>,
    pub overflowed: bool,
    pub signon_buffers: usize,
    pub baseline: Vec<u8>,
    pub clients: HashMap<ActorId, Vec<u8>>,
    pub signon: Vec<QueuedMessage>,
    pub admitted: HashMap<ActorId, usize>,
}

/// Duplicate-cursor guard for admitted maps.
pub fn admitted_unique(cursors: &[usize]) -> bool {
    cursors.iter().collect::<HashSet<_>>().len() == cursors.len()
}
