// SPDX-License-Identifier: GPL-2.0-or-later
//! Session ownership kernels.
//! Port of the separable parts of `src/world/session/session.ts`
//! (`SessionConnection`, `SessionMode`).
//!
//! `WorldLifetime`, `SessionClient`, `SessionSeat`, and `EngineSession`
//! stay host-bound: they own `Simulation`/`SeatPresentation` host traits
//! that have no Rust counterpart yet.

use quake_contracts::identity::ClientId;

use crate::resources::{CloseError, ResourceScope, SessionResource};

/// Connection kind (`"loopback" | "remote" | "demo"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionConnectionKind {
    Loopback,
    Remote,
    Demo,
}

impl SessionConnectionKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SessionConnectionKind::Loopback => "loopback",
            SessionConnectionKind::Remote => "remote",
            SessionConnectionKind::Demo => "demo",
        }
    }
}

/// A connection's reliable channel/download handles survive replacement
/// of its active world.
pub struct SessionConnection {
    scope: ResourceScope,
    client: ClientId,
    kind: SessionConnectionKind,
}

impl SessionConnection {
    pub fn new(client: ClientId, kind: SessionConnectionKind) -> Self {
        Self {
            scope: ResourceScope::new(&format!("Client {} {} connection", client.slot(), kind.as_str())),
            client,
            kind,
        }
    }

    pub fn client(&self) -> &ClientId {
        &self.client
    }

    pub fn kind(&self) -> SessionConnectionKind {
        self.kind
    }

    pub fn is_closed(&self) -> bool {
        self.scope.is_closed()
    }

    pub fn assert_open(&self) -> Result<(), String> {
        self.scope.assert_open()
    }

    pub fn defer(&mut self, cleanup: impl FnMut() -> Result<(), String> + 'static) -> Result<(), String> {
        self.scope.defer(cleanup)
    }

    pub fn own(&mut self, resource: impl SessionResource + 'static) -> Result<(), String> {
        self.scope.own(resource)
    }

    pub fn close(&mut self) -> Result<(), CloseError> {
        self.scope.close()
    }

    pub fn scope(&self) -> &ResourceScope {
        &self.scope
    }
}

impl SessionResource for SessionConnection {
    fn close(&mut self) -> Result<(), String> {
        self.scope.close().map_err(|error| error.to_string())
    }
}

/// `SessionMode` in `src/world/session/session.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionMode {
    Headless,
    Local,
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn connection_names_and_kinds() {
        let owner = create_identity_owner("session-test");
        let client = owner.client(3, 1);
        let connection = SessionConnection::new(client.clone(), SessionConnectionKind::Loopback);
        assert_eq!(connection.client(), &client);
        assert_eq!(connection.kind(), SessionConnectionKind::Loopback);
        assert_eq!(SessionConnectionKind::Loopback.as_str(), "loopback");
        assert_eq!(SessionConnectionKind::Remote.as_str(), "remote");
        assert_eq!(SessionConnectionKind::Demo.as_str(), "demo");
        assert!(!connection.is_closed());
    }

    #[test]
    fn connection_close_is_idempotent() {
        let owner = create_identity_owner("session-test");
        let client = owner.client(0, 1);
        let mut connection = SessionConnection::new(client, SessionConnectionKind::Remote);
        let order = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let first = order.clone();
        connection.defer(move || {
            first.borrow_mut().push("first");
            Ok(())
        }).unwrap();
        let second = order.clone();
        connection.defer(move || {
            second.borrow_mut().push("second");
            Ok(())
        }).unwrap();
        connection.close().unwrap();
        assert!(connection.is_closed());
        // Reverse acquisition order.
        assert_eq!(order.borrow().as_slice(), ["second", "first"]);
        // Second close is a no-op.
        connection.close().unwrap();
        assert!(connection.assert_open().is_err());
    }

    #[test]
    fn session_modes() {
        assert_eq!(SessionMode::Headless, SessionMode::Headless);
        assert_ne!(SessionMode::Headless, SessionMode::Local);
    }
}
