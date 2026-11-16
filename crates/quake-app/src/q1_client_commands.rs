// NEEDS-LIB-REGISTRATION: pub mod q1_client_commands; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 client command actor resolution.
//!
//! Port of `resolveQ1HostCommandActor` from
//! `src/app/bootstrap/q1-client-commands.ts` (pure core; the
//! command registration itself, `registerQ1ClientCommands`, is
//! covered by the `Q1_HOST_COMMANDS` / `Q1_NET_COMMANDS` / alias
//! kernels in `scores.rs`).
//!
//! The TS `script`-origin unwrap loop (`while origin.kind ===
//! "script": origin = origin.caller`) is the caller's job; this
//! kernel takes the already-unwrapped origin. Actor and client
//! ids are carried as `i64` slots.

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
        let wanted: i64 = digits.parse().unwrap_or(0);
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
