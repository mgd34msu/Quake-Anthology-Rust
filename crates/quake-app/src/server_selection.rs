// SPDX-License-Identifier: GPL-2.0-or-later
//! Server-definition selection routing.
//! Port of the dispatch core of `src/settings/server/selection.ts`
//! (`serverDefinitionsForSelection`): only collections with an installed
//! source consumer are admitted. Definition bodies stay in their owners.

use quake_core::server_q2_owner::{collection_ids, ServerCollection};

use crate::q1_match_settings::Q1MatchProgram;

/// Selection routing outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerSelectionKind {
    Q1(Q1MatchProgram),
    Q2 {
        collections: Vec<ServerCollection>,
        rerelease: bool,
    },
    Q3 {
        missionpack: bool,
        combat: bool,
    },
    None,
}

/// `serverDefinitionsForSelection` routing over provider prefixes and
/// content markers.
pub fn server_selection_kind(
    source_provider: &str,
    source_content: &str,
    match_provider: &str,
    match_content: &str,
    combat_provider: &str,
) -> ServerSelectionKind {
    if source_provider.starts_with("q1:") {
        let program = if source_content.contains(":rogue:") {
            Q1MatchProgram::Rogue
        } else if source_content.contains(":ctf:") {
            Q1MatchProgram::Ctf
        } else {
            Q1MatchProgram::Standard
        };
        return ServerSelectionKind::Q1(program);
    }
    if source_provider.starts_with("q2:") {
        let rerelease = source_content.contains(":rerelease:");
        return ServerSelectionKind::Q2 {
            collections: collection_ids(
                match_provider,
                combat_provider.starts_with("q2:"),
                rerelease,
            ),
            rerelease,
        };
    }
    if source_provider.starts_with("q3:") {
        return ServerSelectionKind::Q3 {
            missionpack: match_content.contains("missionpack"),
            combat: combat_provider.starts_with("q3:"),
        };
    }
    ServerSelectionKind::None
}
