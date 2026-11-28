// SPDX-License-Identifier: GPL-2.0-or-later
//! Equipment contracts.
//! Port of `src/contracts/equipment.ts` (`SharedGrappleControl`).

use crate::content::GrappleSelection;
use crate::identity::ActorId;

/// Grapple mechanic selection (`mechanic` field of `GrappleSelection`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleMechanic {
    Q1Threewave,
    Q2Ctf,
    Q2Lmctf,
    Q3Qvm,
}

impl GrappleMechanic {
    pub fn name(self) -> &'static str {
        match self {
            Self::Q1Threewave => "q1-threewave",
            Self::Q2Ctf => "q2-ctf",
            Self::Q2Lmctf => "q2-lmctf",
            Self::Q3Qvm => "q3-qvm",
        }
    }
}

/// Edition of a grapple mechanic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleEdition {
    Classic,
    Rerelease,
}

/// `SharedGrappleControl` in `src/contracts/equipment.ts`.
///
/// Selected engine controls share values while each client retains its own
/// unrelated settings. The host implementation enforces the mechanic rules;
/// this trait is the pure contract.
pub trait SharedGrappleControl {
    /// The active grapple selection.
    fn selection(&self) -> &GrappleSelection;
    /// Whether the native slot is enabled for the mechanic.
    fn native_slot(&self, mechanic: GrappleMechanic) -> bool;
    /// Apply input hold state for an actor (idempotent).
    fn input(&mut self, actor: ActorId, held: bool);
    /// Release the grapple for an actor.
    fn release(&mut self, actor: ActorId);
    /// Whether the actor is currently pulling.
    fn pulling(&self, actor: &ActorId) -> bool;
    /// Gravity scale for the actor: 0 while pulling, 1 otherwise.
    fn gravity_scale(&self, actor: &ActorId) -> u8;
}

/// In-memory reference implementation for tests and host harnesses.
#[derive(Clone, Debug)]
pub struct InMemoryGrappleControl {
    selection: GrappleSelection,
    pulling: Vec<bool>,
}

impl InMemoryGrappleControl {
    pub fn new(selection: GrappleSelection) -> Self {
        Self {
            selection,
            pulling: vec![],
        }
    }
    pub fn set_selection(&mut self, selection: GrappleSelection) {
        self.selection = selection;
        self.pulling.clear();
    }
    fn slot_index(&self, actor: &ActorId) -> usize {
        // Derive a stable slot from the actor's token; identity slot is private,
        // so we bucket by Debug hash: use generation + token bytes.
        // For the pure host this is sufficient; real hosts track per-actor state.
        let debug = format!("{:?}", actor);
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut h = DefaultHasher::new();
        debug.hash(&mut h);
        (h.finish() % 1024) as usize
    }
}

impl SharedGrappleControl for InMemoryGrappleControl {
    fn selection(&self) -> &GrappleSelection {
        &self.selection
    }
    fn native_slot(&self, mechanic: GrappleMechanic) -> bool {
        match &self.selection {
            GrappleSelection::Enabled {
                source: _,
                binding,
                mechanic: mech,
                edition,
            } => {
                // Binding `slot` enables native slot mapping for the classic edition.
                mechanic.name() == mech && binding == "slot" && edition == "classic"
            }
            GrappleSelection::Disabled => false,
        }
    }
    fn input(&mut self, actor: ActorId, held: bool) {
        let idx = self.slot_index(&actor);
        if idx >= self.pulling.len() {
            self.pulling.resize(idx + 1, false);
        }
        self.pulling[idx] = held;
    }
    fn release(&mut self, actor: ActorId) {
        let idx = self.slot_index(&actor);
        if idx < self.pulling.len() {
            self.pulling[idx] = false;
        }
    }
    fn pulling(&self, actor: &ActorId) -> bool {
        let idx = self.slot_index(actor);
        self.pulling.get(idx).copied().unwrap_or(false)
    }
    fn gravity_scale(&self, actor: &ActorId) -> u8 {
        if self.pulling(actor) {
            0
        } else {
            1
        }
    }
}
