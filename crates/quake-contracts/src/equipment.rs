// SPDX-License-Identifier: GPL-2.0-or-later
//! Equipment contracts.
//! Port of `src/contracts/equipment.ts` (`SharedGrappleControl`).

use crate::identity::ActorId;
use crate::content::{GrappleSelection, ProviderReference};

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
        match self { Self::Q1Threewave => "q1-threewave", Self::Q2Ctf => "q2-ctf", Self::Q2Lmctf => "q2-lmctf", Self::Q3Qvm => "q3-qvm" }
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
    pub fn new(selection: GrappleSelection) -> Self { Self { selection, pulling: vec![] } }
    pub fn set_selection(&mut self, selection: GrappleSelection) { self.selection = selection; self.pulling.clear(); }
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
    fn selection(&self) -> &GrappleSelection { &self.selection }
    fn native_slot(&self, mechanic: GrappleMechanic) -> bool {
        match &self.selection {
            GrappleSelection::Enabled { source: _, binding, mechanic: mech, edition } => {
                // Binding `slot` enables native slot mapping for the classic edition.
                mechanic.name() == mech && binding == "slot" && edition == "classic"
            }
            GrappleSelection::Disabled => false,
        }
    }
    fn input(&mut self, actor: ActorId, held: bool) {
        let idx = self.slot_index(&actor);
        if idx >= self.pulling.len() { self.pulling.resize(idx + 1, false); }
        self.pulling[idx] = held;
    }
    fn release(&mut self, actor: ActorId) {
        let idx = self.slot_index(&actor);
        if idx < self.pulling.len() { self.pulling[idx] = false; }
    }
    fn pulling(&self, actor: &ActorId) -> bool {
        let idx = self.slot_index(actor);
        self.pulling.get(idx).copied().unwrap_or(false)
    }
    fn gravity_scale(&self, actor: &ActorId) -> u8 { if self.pulling(actor) { 0 } else { 1 } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::create_identity_owner;

    #[test]
    fn grapple_mechanic_names() {
        assert_eq!(GrappleMechanic::Q1Threewave.name(), "q1-threewave");
        assert_eq!(GrappleMechanic::Q3Qvm.name(), "q3-qvm");
    }

    #[test]
    fn native_slot_disabled() {
        let control = InMemoryGrappleControl::new(GrappleSelection::Disabled);
        assert!(!control.native_slot(GrappleMechanic::Q1Threewave));
    }

    #[test]
    fn input_and_release() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(0, 1);
        let mut control = InMemoryGrappleControl::new(GrappleSelection::Enabled {
            source: ProviderReference { provider: "p".to_string(), content: "q1:classic:id1:1".to_string() },
            binding: "slot".to_string(),
            mechanic: "q1-threewave".to_string(),
            edition: "classic".to_string(),
        });
        assert!(control.native_slot(GrappleMechanic::Q1Threewave));
        assert!(!control.pulling(&actor));
        assert_eq!(control.gravity_scale(&actor), 1);
        control.input(actor.clone(), true);
        assert!(control.pulling(&actor));
        assert_eq!(control.gravity_scale(&actor), 0);
        control.release(actor.clone());
        assert!(!control.pulling(&actor));
        assert_eq!(control.gravity_scale(&actor), 1);
    }

    #[test]
    fn gravity_scale_invariant() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(1, 1);
        let mut control = InMemoryGrappleControl::new(GrappleSelection::Disabled);
        control.input(actor.clone(), true);
        // Pulling is independent of selection; gravity still follows pulling state.
        assert_eq!(control.gravity_scale(&actor), 0);
        control.release(actor.clone());
        assert_eq!(control.gravity_scale(&actor), 1);
    }
}
