// SPDX-License-Identifier: GPL-2.0-or-later
//! Application console cvar routing.
//! Port of `src/app/bootstrap/console.ts`
//! (`ApplicationConsoleRouting`, `q1ConsoleServer`).
//!
//! Session authority and the invoking seat stay separate throughout
//! a command drain. [`ConsoleRoutingLive`] routes real registries
//! like TS; [`ConsoleRouting`] keeps the same precedence over
//! registry-name sets for hosts without live registries.
//!
//! NOTE: the Rust `CommandOrigin::Script` carries no caller chain
//! (the TS contract nests `caller`), so script-unwrapping is
//! host-bound until the contracts crate models it.

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::{SeatId, SessionId};
use quake_core::command_text::source_command_text;
use quake_core::cvars::CvarRegistry;

use crate::frame_time::frame_time_cvar_names_for_dialect;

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

/// Live server view (`ApplicationConsoleServer` in TS): the source
/// registry plus the names a client may also register as mirrors.
/// Routing never reads `shared_names`; like TS it is caller data
/// (frame-time mirrors), carried for the host.
pub struct ConsoleServerLive<'a> {
    pub cvars: &'a CvarRegistry,
    pub shared_names: Vec<String>,
}

/// `q1ConsoleServer` in TS: `q1Source() ?? quakecSource()`; the
/// second source is only consulted when the first is absent.
pub fn q1_console_server<'a>(
    q1_source: impl FnOnce() -> Option<&'a CvarRegistry>,
    quakec_source: impl FnOnce() -> Option<&'a CvarRegistry>,
) -> Option<ConsoleServerLive<'a>> {
    let cvars = q1_source().or_else(quakec_source)?;
    Some(ConsoleServerLive {
        shared_names: frame_time_cvar_names_for_dialect(cvars.dialect)
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        cvars,
    })
}

/// `caller` in TS unwraps nested `script` origins. The Rust
/// `CommandOrigin::Script` carries no caller chain yet, so origins
/// pass through unchanged until the contracts crate models it.
fn caller(origin: &CommandOrigin) -> &CommandOrigin {
    origin
}

/// `sourceCommandText(nameInput)` at the head of TS `owner`: NUL
/// truncates, non-source bytes are an error. The pre-check returns
/// the TS `RangeError` as `Err` instead of the core helper's panic.
fn console_cvar_name(name_input: &str) -> Result<String, String> {
    let text = match name_input.find('\0') {
        Some(index) => &name_input[..index],
        None => name_input,
    };
    if text.chars().any(|character| character as u32 > 255) {
        return Err("Command text requires source bytes".to_string());
    }
    Ok(source_command_text(name_input))
}

/// `ApplicationConsoleRoutingOptions` in TS. Providers are called
/// on every lookup, so the current world/seat registries win.
pub struct ConsoleRoutingLiveOptions<'a> {
    pub fallback: &'a CvarRegistry,
    pub source_dialect: Box<dyn Fn() -> CommandDialect + 'a>,
    pub server: Box<dyn Fn() -> Option<ConsoleServerLive<'a>> + 'a>,
    pub seat: Box<dyn Fn(&SeatId) -> Option<&'a CvarRegistry> + 'a>,
    /// A `None` id selects the primary input seat for local startup commands.
    pub input: Option<Box<dyn Fn(Option<&SeatId>) -> Option<&'a CvarRegistry> + 'a>>,
    /// Existing input tuning variables retain their movement provider's cvar policy.
    pub movement: Option<Box<dyn Fn() -> Option<&'a CvarRegistry> + 'a>>,
    pub shared: Option<Box<dyn Fn() -> Option<&'a CvarRegistry> + 'a>>,
}

/// `CvarOwners` in TS: the registries one lookup may route to.
struct LiveOwners<'a, 's> {
    server: Option<ConsoleServerLive<'a>>,
    seat: Option<&'a CvarRegistry>,
    input: Option<&'a CvarRegistry>,
    movement: Option<&'a CvarRegistry>,
    origin: &'s CommandOrigin,
}

/// `ApplicationConsoleRouting` in TS, over live registries.
pub struct ConsoleRoutingLive<'a> {
    options: ConsoleRoutingLiveOptions<'a>,
    closed: bool,
}

impl<'a> ConsoleRoutingLive<'a> {
    pub fn new(options: ConsoleRoutingLiveOptions<'a>) -> Result<Self, String> {
        if (options.source_dialect)() != options.fallback.dialect {
            return Err("Console dialect must match the source game".to_string());
        }
        Ok(Self {
            options,
            closed: false,
        })
    }

    fn owners<'s>(&self, source: &'s CommandContext) -> Result<LiveOwners<'a, 's>, String> {
        if self.closed {
            return Err("Application console owner is closed".to_string());
        }
        let dialect = (self.options.source_dialect)();
        if source.session != self.options.fallback.context.session {
            return Err("Console command belongs to another session".to_string());
        }
        if dialect != self.options.fallback.dialect {
            return Err("Changing source command dialect requires a new console owner".to_string());
        }
        let server = (self.options.server)();
        let origin = caller(&source.origin);
        if matches!(origin, CommandOrigin::RemoteClient { .. }) {
            return Err("Remote client cvars require an explicit client owner".to_string());
        }
        let seat = match origin {
            CommandOrigin::LocalSeat { seat, .. } => (self.options.seat)(seat),
            _ => None,
        };
        let input = if matches!(origin, CommandOrigin::ServerConsole) {
            None
        } else {
            match &self.options.input {
                Some(input) => input(match origin {
                    CommandOrigin::LocalSeat { seat, .. } => Some(seat),
                    _ => None,
                }),
                None => None,
            }
        };
        let movement = match &self.options.movement {
            Some(movement) => movement(),
            None => None,
        };
        if let Some(movement) = movement {
            if movement.context.session != source.session {
                return Err("Movement cvars belong to another session".to_string());
            }
        }
        for registry in [server.as_ref().map(|server| server.cvars), seat, input] {
            let Some(registry) = registry else { continue };
            if registry.context.session != source.session || registry.dialect != dialect {
                return Err("Console cvar registry has another session or source dialect".to_string());
            }
        }
        if let Some(input) = input {
            if !matches!(caller(&input.context.origin), CommandOrigin::LocalSeat { .. }) {
                return Err("Mouse settings require a local seat owner".to_string());
            }
        }
        if let CommandOrigin::LocalSeat {
            seat: origin_seat,
            client: origin_client,
        } = origin
        {
            // TS also checks `origin.client.session`; `ClientId`
            // exposes no session token yet, so only the seat leg runs.
            if origin_seat.token() != source.session.token() {
                return Err("Console seat belongs to another session".to_string());
            }
            for registry in [seat, input] {
                let Some(registry) = registry else { continue };
                match caller(&registry.context.origin) {
                    CommandOrigin::LocalSeat { seat, client }
                        if seat == origin_seat && client == origin_client => {}
                    _ => return Err("Console cvar registry belongs to another seat".to_string()),
                }
            }
        }
        Ok(LiveOwners {
            server,
            seat,
            input,
            movement,
            origin,
        })
    }

    /// `owner(name, source)` in TS: the registry that owns `name`.
    pub fn owner(&self, name_input: &str, source: &CommandContext) -> Result<&'a CvarRegistry, String> {
        let name = console_cvar_name(name_input)?;
        let owners = self.owners(source)?;
        let shared = match &self.options.shared {
            Some(shared) => shared(),
            None => None,
        };
        if let Some(shared) = shared {
            if shared.find(&name).is_some() {
                return Ok(shared);
            }
        }
        // The current world defines the meaning of names also declared by selected content.
        if let Some(server) = &owners.server {
            if server.cvars.find(&name).is_some() {
                return Ok(server.cvars);
            }
        }
        if let Some(input) = owners.input {
            if input.find(&name).is_some() {
                return Ok(input);
            }
        }
        let seat_has = owners
            .seat
            .map(|seat| seat.find(&name).is_some())
            .unwrap_or(false);
        let movement_has = owners
            .movement
            .map(|movement| movement.find(&name).is_some())
            .unwrap_or(false);
        if let (Some(seat), Some(movement)) = (owners.seat, owners.movement) {
            if seat_has && movement_has && !std::ptr::eq(seat, movement) {
                return Err(format!(
                    "Console cvar {name} has conflicting seat and movement declarations"
                ));
            }
        }
        if seat_has {
            if let Some(seat) = owners.seat {
                return Ok(seat);
            }
        }
        if movement_has {
            if let Some(movement) = owners.movement {
                return Ok(movement);
            }
        }
        if self.options.fallback.find(&name).is_some() {
            return Ok(self.options.fallback);
        }
        if matches!(owners.origin, CommandOrigin::ServerConsole) {
            if let Some(server) = &owners.server {
                return Ok(server.cvars);
            }
        }
        Ok(owners.seat.unwrap_or(self.options.fallback))
    }

    /// `visible(source)` in TS: every registry a lookup may see, in
    /// shared/input/server/seat/movement/fallback order, deduplicated
    /// by registry identity.
    pub fn visible(&self, source: &CommandContext) -> Result<Vec<&'a CvarRegistry>, String> {
        let owners = self.owners(source)?;
        let shared = match &self.options.shared {
            Some(shared) => shared(),
            None => None,
        };
        let mut registries: Vec<&'a CvarRegistry> = Vec::new();
        let mut add = |registry: &'a CvarRegistry| {
            if !registries
                .iter()
                .any(|kept| std::ptr::eq(*kept, registry))
            {
                registries.push(registry);
            }
        };
        if let Some(shared) = shared {
            add(shared);
        }
        if let Some(input) = owners.input {
            add(input);
        }
        if let Some(server) = &owners.server {
            add(server.cvars);
        }
        if let Some(seat) = owners.seat {
            add(seat);
        }
        if let Some(movement) = owners.movement {
            add(movement);
        }
        add(self.options.fallback);
        Ok(registries)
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
