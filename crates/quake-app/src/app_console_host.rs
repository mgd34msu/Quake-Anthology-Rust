// SPDX-License-Identifier: GPL-2.0-or-later
//! Application console cvar routing.
//! Port of `src/app/bootstrap/console.ts`
//! (`ApplicationConsoleRouting`, `q1ConsoleServer`).
//!
//! Session authority and the invoking seat stay separate throughout
//! a command drain. Routing precedence is real and tested over
//! registry-name sets; the simulation/source owner stays a
//! [`ConsoleServer`] seam like `ApplicationConsoleServer` in TS.
//!
//! NOTE: the Rust `CommandOrigin::Script` carries no caller chain
//! (the TS contract nests `caller`), so script-unwrapping is
//! host-bound until the contracts crate models it.

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::SessionId;
use quake_core::cvars::CvarRegistry;

/// Server cvar view (`ApplicationConsoleServer` in TS).
#[derive(Clone, Debug)]
pub struct ConsoleServer {
    pub dialect: CommandDialect,
    pub session: SessionId,
    pub names: Vec<String>,
}

impl ConsoleServer {
    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|candidate| candidate == name)
    }
}

/// Which registry owns a cvar name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CvarOwner {
    Shared,
    Server,
    Input,
    Seat,
    Movement,
    Fallback,
}

/// `ApplicationConsoleRouting` owner resolution over name sets.
///
/// The TS class routes `CvarRegistry` instances; here registries are
/// modeled as dialect + session + name sets so precedence and
/// session/dialect validation stay testable without host wiring.
pub struct ConsoleRouting {
    fallback_dialect: CommandDialect,
    fallback_session: SessionId,
    server: Option<ConsoleServer>,
    shared_names: Vec<String>,
    closed: bool,
}

impl ConsoleRouting {
    /// Full constructor against a real fallback registry.
    pub fn with_fallback(fallback: &CvarRegistry, server: Option<ConsoleServer>, shared_names: Vec<String>) -> Result<Self, String> {
        Ok(Self {
            fallback_dialect: fallback.dialect,
            fallback_session: fallback.context.session.clone(),
            server,
            shared_names,
            closed: false,
        })
    }

    /// `owner(name, source)`: shared, then server, then input, then
    /// seat/movement, then fallback; server-console origin falls back
    /// to the server registry when unnamed elsewhere.
    pub fn owner(
        &self,
        name: &str,
        source: &CommandContext,
        seat: Option<&[String]>,
        input: Option<&[String]>,
        movement: Option<&[String]>,
        has_fallback_name: bool,
    ) -> Result<CvarOwner, String> {
        if self.closed {
            return Err("Application console owner is closed".to_string());
        }
        if source.session != self.fallback_session {
            return Err("Console command belongs to another session".to_string());
        }
        if matches!(source.origin, CommandOrigin::RemoteClient { .. }) {
            return Err("Remote client cvars require an explicit client owner".to_string());
        }
        if self.shared_names.iter().any(|candidate| candidate == name) {
            return Ok(CvarOwner::Shared);
        }
        if let Some(server) = &self.server {
            if server.has(name) {
                return Ok(CvarOwner::Server);
            }
        }
        if input.map(|names| names.iter().any(|candidate| candidate == name)).unwrap_or(false) {
            return Ok(CvarOwner::Input);
        }
        let seat_has = seat.map(|names| names.iter().any(|candidate| candidate == name)).unwrap_or(false);
        let movement_has = movement.map(|names| names.iter().any(|candidate| candidate == name)).unwrap_or(false);
        let same_registry = match (seat, movement) {
            (Some(s), Some(m)) => std::ptr::eq(s, m),
            (None, None) => true,
            _ => false,
        };
        if seat_has && movement_has && !same_registry {
            return Err(format!("Console cvar {name} has conflicting seat and movement declarations"));
        }
        if seat_has {
            return Ok(CvarOwner::Seat);
        }
        if movement_has {
            return Ok(CvarOwner::Movement);
        }
        if has_fallback_name {
            return Ok(CvarOwner::Fallback);
        }
        if matches!(source.origin, CommandOrigin::ServerConsole) && self.server.is_some() {
            return Ok(CvarOwner::Server);
        }
        if seat.is_some() {
            return Ok(CvarOwner::Seat);
        }
        Ok(CvarOwner::Fallback)
    }

    pub fn fallback_dialect(&self) -> CommandDialect {
        self.fallback_dialect
    }

    pub fn close(&mut self) {
        self.closed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    fn context(owner: &quake_contracts::identity::IdentityOwner) -> CommandContext {
        CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        }
    }

    fn routing(owner: &quake_contracts::identity::IdentityOwner, server_names: Vec<String>) -> ConsoleRouting {
        ConsoleRouting {
            fallback_dialect: CommandDialect::Q1Netquake,
            fallback_session: owner.session().clone(),
            server: Some(ConsoleServer {
                dialect: CommandDialect::Q1Netquake,
                session: owner.session().clone(),
                names: server_names,
            }),
            shared_names: vec!["shared_cvar".to_string()],
            closed: false,
        }
    }

    #[test]
    fn precedence_prefers_shared_then_server_then_seat() {
        let owner = create_identity_owner("routing");
        let routing = routing(&owner, vec!["timing".to_string()]);
        let source = context(&owner);
        assert_eq!(
            routing.owner("shared_cvar", &source, None, None, None, false).unwrap(),
            CvarOwner::Shared
        );
        assert_eq!(
            routing.owner("timing", &source, None, None, None, true).unwrap(),
            CvarOwner::Server
        );
        assert_eq!(
            routing
                .owner("move", &source, Some(&["move".to_string()]), None, None, true)
                .unwrap(),
            CvarOwner::Seat
        );
        assert_eq!(
            routing.owner("fallback_cvar", &source, None, None, None, true).unwrap(),
            CvarOwner::Fallback
        );
        assert_eq!(
            routing
                .owner("look", &source, None, Some(&["look".to_string()]), None, false)
                .unwrap(),
            CvarOwner::Input
        );
        assert_eq!(
            routing
                .owner("jump", &source, None, None, Some(&["jump".to_string()]), false)
                .unwrap(),
            CvarOwner::Movement
        );
    }

    #[test]
    fn remote_client_rejected() {
        let owner = create_identity_owner("remote");
        let routing = routing(&owner, Vec::new());
        let source = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::RemoteClient { client: owner.client(0, 0) },
            producer: None,
        };
        assert_eq!(
            routing.owner("x", &source, None, None, None, false),
            Err("Remote client cvars require an explicit client owner".to_string())
        );
    }

    #[test]
    fn foreign_session_rejected() {
        let owner = create_identity_owner("mine");
        let other = create_identity_owner("other");
        let routing = routing(&owner, Vec::new());
        let source = context(&other);
        assert!(routing.owner("x", &source, None, None, None, false).is_err());
    }

    #[test]
    fn seat_movement_conflict_reported() {
        let owner = create_identity_owner("conflict");
        let routing = routing(&owner, Vec::new());
        let source = context(&owner);
        let seat = vec!["jump".to_string()];
        let movement = vec!["jump".to_string()];
        assert!(routing.owner("jump", &source, Some(&seat), None, Some(&movement), false).is_err());
        // Same registry on both sides is not a conflict.
        assert_eq!(
            routing.owner("jump", &source, Some(&seat), None, Some(&seat), false).unwrap(),
            CvarOwner::Seat
        );
    }

    #[test]
    fn server_console_origin_falls_back_to_server() {
        let owner = create_identity_owner("server-console");
        let routing = routing(&owner, vec!["timing".to_string()]);
        let source = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::ServerConsole,
            producer: None,
        };
        assert_eq!(
            routing.owner("unnamed", &source, None, None, None, false).unwrap(),
            CvarOwner::Server
        );
    }

    #[test]
    fn closed_routing_rejected() {
        let owner = create_identity_owner("closed");
        let mut routing = routing(&owner, Vec::new());
        routing.close();
        let source = context(&owner);
        assert_eq!(
            routing.owner("x", &source, None, None, None, false),
            Err("Application console owner is closed".to_string())
        );
    }
}
