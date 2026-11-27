// SPDX-License-Identifier: GPL-2.0-or-later
//! Command dialect and context.
//! Port of `src/contracts/common.ts`.

use crate::identity::{ClientId, ProviderId, SeatId, SessionId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandDialect {
    Q1Netquake,
    Q1Quakeworld,
    Q2Classic,
    Q2Rerelease,
    Q3,
}

/// Command origin (`CommandOrigin` in `src/contracts/common.ts`).
/// `Script` nests its caller exactly as TS
/// (`{ kind: "script", name, caller }`).
#[derive(Clone, Debug)]
pub enum CommandOrigin {
    LocalConsole,
    ServerConsole,
    LocalSeat {
        seat: SeatId,
        client: ClientId,
    },
    RemoteClient {
        client: ClientId,
    },
    Script {
        name: String,
        caller: Box<CommandOrigin>,
    },
}

impl CommandOrigin {
    /// Script origin wrapping `caller` (`{ kind: "script", name, caller }`).
    pub fn script(name: &str, caller: CommandOrigin) -> Self {
        CommandOrigin::Script {
            name: name.to_string(),
            caller: Box::new(caller),
        }
    }

    /// Base origin under any script chain (`while (origin.kind ===
    /// "script") origin = origin.caller` in TS).
    pub fn base(&self) -> &CommandOrigin {
        let mut origin = self;
        while let CommandOrigin::Script { caller, .. } = origin {
            origin = caller;
        }
        origin
    }

    /// Nested script count (`scriptDepth` in TS).
    pub fn script_depth(&self) -> usize {
        let mut depth = 0;
        let mut origin = self;
        while let CommandOrigin::Script { caller, .. } = origin {
            depth += 1;
            origin = caller;
        }
        depth
    }

    /// Script name when this origin is a script frame.
    pub fn script_name(&self) -> Option<&str> {
        match self {
            CommandOrigin::Script { name, .. } => Some(name),
            _ => None,
        }
    }

    /// Caller origin when this origin is a script frame.
    pub fn caller(&self) -> Option<&CommandOrigin> {
        match self {
            CommandOrigin::Script { caller, .. } => Some(caller),
            _ => None,
        }
    }
}

/// A buffered chunk retains this context through insertions, nested execution, and wait.
#[derive(Clone, Debug)]
pub struct CommandContext {
    pub session: SessionId,
    pub origin: CommandOrigin,
    pub producer: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CvarInfoTarget {
    ClientUserinfo,
    ServerInfo,
}

pub type ModuleIdentity = String;

#[allow(dead_code)]
fn _assert_types() {
    let _ = std::mem::size_of::<ProviderId>();
}
