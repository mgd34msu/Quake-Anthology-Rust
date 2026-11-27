// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 client commands.
//!
//! Port of `src/app/bootstrap/q1-client-commands.ts`
//! (`registerQ1ClientCommands`, `resolveQ1HostCommandActor`).
//! The TS `script`-origin unwrap loop
//! (`while origin.kind === "script": origin = origin.caller`)
//! is the caller\'s job where script chains exist; this kernel
//! takes the already-unwrapped origin. Actor and client ids are
//! carried as `i64` slots.
//!
//! The view-command half of `registerQ1ClientCommands`
//! (`registerQ1ViewCommands` from `q1-client-settings.ts`) is a
//! fact plan over the buffer in `scores.rs`
//! (`q1_view_command_plan`); the host registers those closures.
//! This module owns the host-command half (definitions,
//! dialect gate, aliasing, giveall args) plus actor resolution.

use quake_contracts::common::{CommandDialect, CommandOrigin};
use quake_contracts::identity::SeatId;

/// Origin of a command after unwrapping script callers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1CommandOrigin {
    /// `server-console`: may name a client slot as argv[0].
    ServerConsole,
    /// `remote-client`: binds to the origin client.
    RemoteClient { client: i64 },
    /// `local-seat`: binds to the origin client.
    LocalSeat { client: i64 },
    /// Any other origin (including missing): use the local actor.
    Other,
}

/// One admitted player: the actor to return, its client id, and
/// its numeric client slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q1PlayerSlot {
    pub actor: i64,
    pub client: i64,
    pub slot: i64,
}

/// `resolveQ1HostCommandActor` (pure core).
///
/// `takes_arguments` mirrors the TS flag: when true the command
/// consumes its own arguments and the caller's slot rule is
/// skipped. Error strings match the TS throws verbatim.
pub fn q1_host_command_actor(
    name: &str,
    args: &[&str],
    origin: Q1CommandOrigin,
    players: &[Q1PlayerSlot],
    local_actor: i64,
    takes_arguments: bool,
) -> Result<i64, String> {
    if matches!(origin, Q1CommandOrigin::ServerConsole) {
        let target = args.first().copied();
        let is_digits = target
            .map(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or(false);
        if (!takes_arguments && args.len() != 1) || !is_digits {
            let connected = if players.is_empty() {
                "none".to_string()
            } else {
                players
                    .iter()
                    .map(|p| p.slot.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            return Err(format!(
                "Usage: {name} <client slot>; connected slots: {connected}"
            ));
        }
        let digits = target.unwrap_or_default();
        let wanted: i64 = match digits.parse() {
            Ok(value) => value,
            Err(_) => return Err(format!("Client slot {digits} is not on the server")),
        };
        return match players.iter().find(|p| p.slot == wanted) {
            Some(player) => Ok(player.actor),
            None => Err(format!("Client slot {digits} is not on the server")),
        };
    }
    if !takes_arguments && !args.is_empty() {
        return Err(format!(
            "{name}: only the server console may select a client slot"
        ));
    }
    let origin_client = match origin {
        Q1CommandOrigin::RemoteClient { client } | Q1CommandOrigin::LocalSeat { client } => {
            Some(client)
        }
        _ => None,
    };
    if let Some(client) = origin_client {
        return match players.iter().find(|p| p.client == client) {
            Some(player) => Ok(player.actor),
            None => Err("Command requires an admitted client".to_string()),
        };
    }
    Ok(local_actor)
}

/// One Q1 host-command definition from `registerQ1ClientCommands`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q1ClientCommandDefinition {
    pub name: &'static str,
    pub summary: &'static str,
    pub usage: &'static str,
    pub examples: &'static [&'static str],
}

/// Base Q1 host commands (always registered).
pub const Q1_BASE_CLIENT_COMMANDS: &[Q1ClientCommandDefinition] = &[
    Q1ClientCommandDefinition {
        name: "god",
        summary: "Toggle god mode; multiplayer authority controls cheat access.",
        usage: "god [client slot: server console only]",
        examples: &["god"],
    },
    Q1ClientCommandDefinition {
        name: "notarget",
        summary: "Toggle monster targeting immunity; multiplayer authority controls cheat access.",
        usage: "notarget [client slot: server console only]",
        examples: &["notarget"],
    },
    Q1ClientCommandDefinition {
        name: "noclip",
        summary: "Toggle movement through walls; multiplayer authority controls cheat access.",
        usage: "noclip [client slot: server console only]",
        examples: &["noclip"],
    },
    Q1ClientCommandDefinition {
        name: "give",
        summary: "Give all, health, armor, weapons, ammo, keys, or a named item; source authority controls cheat access.",
        usage: "give [client slot: server console only] <all|health|armor|weapons|ammo|keys|item> [amount]",
        examples: &["give all", "give health 100"],
    },
    Q1ClientCommandDefinition {
        name: "giveall",
        summary: "Give the source all grant, including the currently selected arsenal.",
        usage: "giveall [client slot: server console only]",
        examples: &["giveall"],
    },
    Q1ClientCommandDefinition {
        name: "kill",
        summary: "Suicide through the source game's player lifecycle.",
        usage: "kill [client slot: server console only]",
        examples: &["kill"],
    },
    Q1ClientCommandDefinition {
        name: "suicide",
        summary: "Alias for kill.",
        usage: "suicide [client slot: server console only]",
        examples: &["suicide"],
    },
    Q1ClientCommandDefinition {
        name: "fly",
        summary: "Toggle flying with collision; source authority controls cheat access.",
        usage: "fly [client slot: server console only]",
        examples: &["fly"],
    },
];

/// Netquake/QuakeWorld-only Q1 host commands.
pub const Q1_NET_CLIENT_COMMANDS: &[Q1ClientCommandDefinition] = &[
    Q1ClientCommandDefinition {
        name: "pause",
        summary: "Toggle server pause when pausable permits it.",
        usage: "pause [client slot: server console only]",
        examples: &["pause"],
    },
    Q1ClientCommandDefinition {
        name: "status",
        summary: "Show the current source server and connected players.",
        usage: "status [client slot: server console only]",
        examples: &["status"],
    },
    Q1ClientCommandDefinition {
        name: "ping",
        summary: "Show measured client round trip times.",
        usage: "ping [client slot: server console only]",
        examples: &["ping"],
    },
];

/// Whether the dialect gets the net-only commands
/// (`pause`/`status`/`ping`).
pub fn q1_is_net_dialect(dialect: CommandDialect) -> bool {
    matches!(
        dialect,
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
    )
}

/// All host-command definitions for the dialect.
pub fn q1_client_commands_for_dialect(
    dialect: CommandDialect,
) -> Vec<&'static Q1ClientCommandDefinition> {
    let mut out: Vec<&'static Q1ClientCommandDefinition> = Q1_BASE_CLIENT_COMMANDS.iter().collect();
    if q1_is_net_dialect(dialect) {
        out.extend(Q1_NET_CLIENT_COMMANDS.iter());
    }
    out
}

/// `registerQ1ClientCommands` fact plan: definitions to register
/// given the dialect and already-registered names. The host
/// registers one closure per returned definition (with its
/// `summary`/`usage`/`examples`) and unregisters exactly these
/// on release. View commands are planned separately via
/// `scores::q1_view_command_plan`.
pub fn q1_client_command_plan(
    dialect: CommandDialect,
    existing: &[String],
) -> Vec<&'static Q1ClientCommandDefinition> {
    q1_client_commands_for_dialect(dialect)
        .into_iter()
        .filter(|def| !existing.iter().any(|known| known == def.name))
        .collect()
}

/// Execute-time alias (`giveall` -> `give`, `suicide` -> `kill`,
/// else passthrough).
pub fn q1_execute_name(name: &str) -> &str {
    match name {
        "giveall" => "give",
        "suicide" => "kill",
        _ => name,
    }
}

/// Invocation args (`giveall` appends `all` from the server
/// console, else replaces with `all`; others pass through).
/// `from_console` is `origin.kind === "server-console"`.
pub fn q1_invocation_args(name: &str, args: &[String], from_console: bool) -> Vec<String> {
    if name != "giveall" {
        return args.to_vec();
    }
    let refs: Vec<&str> = args.iter().map(|item| item.as_str()).collect();
    crate::scores::q1_giveall_args(&refs, from_console)
}

/// Invocation args keyed by the simplified origin.
pub fn q1_invocation_args_for_origin(
    name: &str,
    args: &[String],
    origin: Q1CommandOrigin,
) -> Vec<String> {
    let from_console = matches!(origin, Q1CommandOrigin::ServerConsole);
    q1_invocation_args(name, args, from_console)
}

/// `execute(..., origin.kind === "local-seat" ? origin.seat : null, ...)`
/// over the contract origin (which carries the real `SeatId`).
/// Script layers are unwrapped first (`while origin.kind === "script"`),
/// matching the TS registration handler.
pub fn q1_seat_for_origin(origin: &CommandOrigin) -> Option<SeatId> {
    match origin.base() {
        CommandOrigin::LocalSeat { seat, .. } => Some(seat.clone()),
        _ => None,
    }
}

/// Host seam for Q1 `CommandBuffer` registration (same shape as
/// the Q2 `ClientCommandHost` seam).
pub trait Q1CommandHost {
    fn exists(&self, name: &str) -> bool;
    fn register(&mut self, name: &str) -> Result<(), String>;
    fn unregister(&mut self, name: &str);
}

/// `registerQ1ClientCommands` (host-command half): registers
/// every missing command for the dialect; returns registered names.
/// Existing names are skipped, mirroring
/// `if (commands.exists(name)) continue`.
pub fn register_q1_client_commands<H: Q1CommandHost>(
    host: &mut H,
    dialect: CommandDialect,
) -> Result<Vec<String>, String> {
    let mut registered: Vec<String> = Vec::new();
    for definition in q1_client_commands_for_dialect(dialect) {
        if host.exists(definition.name) {
            continue;
        }
        host.register(definition.name)?;
        registered.push(definition.name.to_string());
    }
    Ok(registered)
}

/// Release half: unregister everything previously registered
/// (TS also releases the view-command closure first).
pub fn unregister_q1_client_commands<H: Q1CommandHost>(host: &mut H, registered: &[String]) {
    for name in registered {
        host.unregister(name);
    }
}
