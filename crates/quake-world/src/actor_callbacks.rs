// SPDX-License-Identifier: GPL-2.0-or-later
//! Actor callback bindings.
//! Port of the binding table in
//! `src/world/actors/callbacks.ts` (`ActorCallbackTable`):
//! per-actor callback registrations with release cleanup.

/// Actor callback kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorCallbackKind {
    Think,
    Touch,
    Use,
    Pain,
    Die,
}

impl ActorCallbackKind {
    pub fn name(self) -> &'static str {
        match self {
            ActorCallbackKind::Think => "actor.think",
            ActorCallbackKind::Touch => "actor.touch",
            ActorCallbackKind::Use => "actor.use",
            ActorCallbackKind::Pain => "actor.pain",
            ActorCallbackKind::Die => "actor.die",
        }
    }
}

/// One binding: actor plus packed callback flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorBinding {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub think: bool,
    pub touch: bool,
    pub use_: bool,
    pub pain: bool,
    pub die: bool,
}

/// `ActorCallbackTable` bindings (canonical hosts stay host-bound).
#[derive(Clone, Debug, Default)]
pub struct ActorCallbackTable {
    bindings: Vec<ActorBinding>,
}

impl ActorCallbackTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// `bind`.
    pub fn bind(&mut self, binding: ActorBinding) {
        self.bindings.retain(|existing| {
            existing.actor_slot != binding.actor_slot
                || existing.actor_generation != binding.actor_generation
        });
        self.bindings.push(binding);
    }

    pub fn binding(&self, actor_slot: u32, actor_generation: u32) -> Option<&ActorBinding> {
        self.bindings
            .iter()
            .find(|entry| entry.actor_slot == actor_slot && entry.actor_generation == actor_generation)
    }

    /// `onRelease`: unbind a released actor.
    pub fn release(&mut self, actor_slot: u32, actor_generation: u32) {
        self.bindings.retain(|entry| {
            entry.actor_slot != actor_slot || entry.actor_generation != actor_generation
        });
    }

    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    /// Invocation kinds registered for an actor.
    pub fn kinds(&self, actor_slot: u32, actor_generation: u32) -> Vec<ActorCallbackKind> {
        let Some(binding) = self.binding(actor_slot, actor_generation) else {
            return Vec::new();
        };
        let mut kinds = Vec::new();
        if binding.think {
            kinds.push(ActorCallbackKind::Think);
        }
        if binding.touch {
            kinds.push(ActorCallbackKind::Touch);
        }
        if binding.use_ {
            kinds.push(ActorCallbackKind::Use);
        }
        if binding.pain {
            kinds.push(ActorCallbackKind::Pain);
        }
        if binding.die {
            kinds.push(ActorCallbackKind::Die);
        }
        kinds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_bindings() {
        let mut table = ActorCallbackTable::new();
        table.bind(ActorBinding {
            actor_slot: 1,
            actor_generation: 0,
            think: true,
            touch: false,
            use_: false,
            pain: true,
            die: false,
        });
        assert_eq!(table.len(), 1);
        assert_eq!(
            table.kinds(1, 0),
            vec![ActorCallbackKind::Think, ActorCallbackKind::Pain]
        );
        assert_eq!(ActorCallbackKind::Think.name(), "actor.think");
        table.release(1, 0);
        assert!(table.is_empty());
    }
}
