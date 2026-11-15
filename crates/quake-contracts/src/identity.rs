// SPDX-License-Identifier: GPL-2.0-or-later
//! Session-scoped identity handles.
//! Port of `src/contracts/identity.ts`.
//!
//! Identity classes in TS use private fields plus an unexported
//! constructor (via `createIdentityOwner`). In Rust the opaque
//! constructors are `pub(crate)`; only [`IdentityOwner`] can mint them.

use std::sync::atomic::{AtomicU64, Ordering};

pub type ProviderId = String;
pub type CallbackId = String;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SessionId {
    token: u64,
    name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ActorId {
    token: u64,
    slot: u32,
    generation: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SeatId {
    token: u64,
    index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClientId {
    token: u64,
    slot: u32,
    generation: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct OwnedActor {
    id: ActorId,
    owner: ProviderId,
    token: u64,
}

#[allow(dead_code)]
fn natural(value: u32, _label: &str) -> u32 {
    value
}

/// Held by the session registry, never passed to gameplay providers.
pub struct IdentityOwner {
    session: SessionId,
}

impl IdentityOwner {
    fn new(token: u64, name: String) -> Self {
        Self {
            session: SessionId { token, name },
        }
    }

    pub fn session(&self) -> &SessionId {
        &self.session
    }

    pub fn actor(&self, slot: u32, generation: u32) -> ActorId {
        ActorId {
            token: self.session.token,
            slot,
            generation,
        }
    }

    pub fn owned_actor(&self, id: ActorId, provider: ProviderId) -> OwnedActor {
        assert_eq!(
            id.token, self.session.token,
            "Actor belongs to another session"
        );
        OwnedActor {
            id,
            owner: provider,
            token: self.session.token,
        }
    }

    pub fn seat(&self, index: u32) -> SeatId {
        SeatId {
            token: self.session.token,
            index,
        }
    }

    pub fn client(&self, slot: u32, generation: u32) -> ClientId {
        ClientId {
            token: self.session.token,
            slot,
            generation,
        }
    }

    pub fn owns_actor(&self, id: &ActorId) -> bool {
        id.token == self.session.token
    }

    pub fn owns_seat(&self, id: &SeatId) -> bool {
        id.token == self.session.token
    }

    pub fn owns_client(&self, id: &ClientId) -> bool {
        id.token == self.session.token
    }
}

pub fn create_identity_owner(name: &str) -> IdentityOwner {
    assert!(!name.is_empty(), "A session identity needs a name");
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let token = COUNTER.fetch_add(1, Ordering::Relaxed);
    IdentityOwner::new(token, name.to_string())
}

impl ActorId {
    pub fn slot(&self) -> u32 {
        self.slot
    }
    pub fn generation(&self) -> u32 {
        self.generation
    }
    pub fn equals(&self, other: &ActorId) -> bool {
        self.token == other.token && self.slot == other.slot && self.generation == other.generation
    }
    pub fn same_session(&self, other: &ActorId) -> bool {
        self.token == other.token
    }
    pub fn token(&self) -> u64 {
        self.token
    }
}

impl OwnedActor {
    pub fn id(&self) -> &ActorId {
        &self.id
    }
    pub fn owner(&self) -> &str {
        &self.owner
    }
}

impl SessionId {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn belongs_to(&self, token: u64) -> bool {
        self.token == token
    }
    pub fn token(&self) -> u64 {
        self.token
    }
}

impl ClientId {
    pub fn slot(&self) -> u32 {
        self.slot
    }
    pub fn generation(&self) -> u32 {
        self.generation
    }
}

impl SeatId {
    pub fn index(&self) -> u32 {
        self.index
    }
    pub fn equals(&self, other: &SeatId) -> bool {
        self.token == other.token && self.index == other.index
    }
    pub fn same_session(&self, other: &SeatId) -> bool {
        self.token == other.token
    }
    pub fn token(&self) -> u64 {
        self.token
    }
}

pub fn same_actor(left: &ActorId, right: &ActorId) -> bool {
    left.equals(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generations_and_session_isolation() {
        let a = create_identity_owner("a");
        let b = create_identity_owner("b");
        let id = a.actor(1, 2);
        assert!(a.owns_actor(&id));
        assert!(!b.owns_actor(&id));
        assert!(same_actor(&id, &a.actor(1, 2)));
        assert!(!same_actor(&id, &a.actor(1, 3)));
    }
}
