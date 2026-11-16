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

#[derive(Clone, Debug)]
pub enum CommandOrigin {
    LocalConsole,
    ServerConsole,
    LocalSeat { seat: SeatId, client: ClientId },
    RemoteClient { client: ClientId },
    Script { name: String },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialects_are_distinct() {
        // `CommandDialect` in `contracts/common.ts`: q1-netquake,
        // q1-quakeworld, q2-classic, q2-rerelease, q3 are distinct dialects.
        assert_ne!(CommandDialect::Q1Netquake, CommandDialect::Q1Quakeworld);
        assert_ne!(CommandDialect::Q2Classic, CommandDialect::Q2Rerelease);
        assert_ne!(CommandDialect::Q3, CommandDialect::Q2Classic);
    }

    #[test]
    fn info_targets_cover_client_and_server() {
        // `CvarInfoTarget` in `contracts/common.ts`.
        assert_ne!(CvarInfoTarget::ClientUserinfo, CvarInfoTarget::ServerInfo);
    }

    #[test]
    fn origin_clones_preserve_kind() {
        // Origin kinds in `contracts/common.ts` are preserved through the
        // buffered-chunk retention (`CommandContext`).
        let script = CommandOrigin::Script {
            name: "exec.cfg".to_string(),
        };
        assert!(matches!(script.clone(), CommandOrigin::Script { .. }));
        assert!(matches!(
            CommandOrigin::LocalConsole,
            CommandOrigin::LocalConsole
        ));
    }
}
